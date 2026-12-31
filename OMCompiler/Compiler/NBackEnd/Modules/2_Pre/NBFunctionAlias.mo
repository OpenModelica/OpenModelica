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

encapsulated package NBFunctionAlias
"file:        NBFunctionAlias.mo
 package:     NBFunctionAlias
 description: This file contains the functions for the function alias encapsulation module.
"
public
  import Module = NBModule;
protected
  // OF imports
  import Absyn;
  import AbsynUtil;
  import DAE;

  // NF imports
  import Call = NFCall;
  import NFBuiltinFuncs;
  import NFPrefixes;
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import FrontendInline = NFInline;
  import Operator = NFOperator;
  import NFFunction.Function;
  import NFInstNode.InstNode;
  import Statement = NFStatement;
  import SimplifyExp = NFSimplifyExp;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Variable = NFVariable;

  // Backend imports
  import BackendDAE = NBackendDAE;
  import BEquation = NBEquation;
  import Inline = NBInline;
  import NBEquation.{Equation, EquationPointers, EqData, EquationAttributes, EquationKind, Iterator};
  import Partition = NBPartition;
  import Partitioning = NBPartitioning;
  import Replacements = NBReplacements;
  import NBPartitioning.BClock;
  import Slice = NBSlice;
  import BVariable = NBVariable;
  import NBVariable.{VariablePointer, VariablePointers, VarData};

  // Util imports
  import List;
  import StringUtil;
  import UnorderedMap;
public
  function main
    "Wrapper function for any function alias introduction function. This will be
     called during simulation and gets the corresponding subfunction from
     Config."
    extends Module.wrapper;
    input Partition.Kind kind;
    input Boolean afterInline "only alias the calls that inlining introduced";
  protected
    Module.functionAliasInterface func;
  algorithm
    func := if afterInline then functionAliasAfterInline else getModule();

    bdae := match bdae
      local
        VarData varData         "Data containing variable pointers";
        EqData eqData           "Data containing equation pointers";

      case BackendDAE.MAIN(varData = varData, eqData = eqData)
        algorithm
          (varData, eqData) := func(varData, eqData, kind);
          bdae.varData := varData;
          bdae.eqData := eqData;
      then bdae;

      case BackendDAE.HESSIAN(varData = varData, eqData = eqData)
        algorithm
          (varData, eqData) := func(varData, eqData, kind);
          bdae.varData := varData;
          bdae.eqData := eqData;
      then bdae;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end main;

  function getModule
    "Returns the module function that was chosen by the user."
    output Module.functionAliasInterface func;
  protected
    String flag = "default";
  algorithm
    func := match flag
      case "default" then functionAliasDefault;
      /* ... New function alias modules have to be added here */
      else fail();
    end match;
  end getModule;

  function introduceSlicedStateAlias
    "introduces alias for variables that are only partially states to ensure variables are either a state in their entirety or not a state at all.
    to be used in DetectStates, just before the der() calls are resolved.
    1. collect all crefs in der() calls that do not fully access the variable
    2. check if any variable is not fully a state by combining all their sliced der() calls
    3. replace all variables that are not fully states by alias variables and create equations"
    extends Module.functionAliasInterface;
  protected
    UnorderedMap<Call_Id, Call_Aux> aux_map = UnorderedMap.new<Call_Aux>(Call_Id.hash, Call_Id.isEqual);
    list<Pointer<Variable>> new_vars_cont = {}, new_vars_recd = {};
    list<Pointer<Equation>> new_eqns_cont = {};
  algorithm
    () := match (eqData, varData)
      local
        UnorderedMap<ComponentRef,Indices> map = UnorderedMap.new<Indices>(ComponentRef.hash, ComponentRef.isEqual);
        UnorderedSet<ComponentRef> set;
        Pointer<Integer> aux_index = Pointer.create(1);

      case (EqData.EQ_DATA_SIM(), VarData.VAR_DATA_SIM()) algorithm
        // first collect all state slices
        EquationPointers.map(eqData.simulation, function collectSlicedStatesAliasEquation(map = map));
        set := getSlicedStatesSet(map);

        if not UnorderedSet.isEmpty(set) then
          // replace all state slices of variables that are only partially states
          eqData.simulation := EquationPointers.map(eqData.simulation, function introduceSlicedStateAliasEquation(set = set, map = aux_map, aux_index = aux_index));

          // create new state slice variables and corresponding equations for the alias
          (_, new_vars_cont, _, new_vars_recd, _, new_eqns_cont, _) :=
            resolveAux(aux_map, eqData.uniqueIndex, false, {}, new_vars_cont, {}, new_vars_recd, {}, new_eqns_cont, {});
        end if;
      then ();
      else ();
    end match;

    // add the new variables and equations (should only be continuous, states are still considered algebraic)
    varData := VarData.addTypedList(varData, new_vars_cont, VarData.VarType.ALGEBRAIC);
    varData := VarData.addTypedList(varData, new_vars_recd, VarData.VarType.RECORD);
    eqData  := EqData.addTypedList(eqData, new_eqns_cont, EqData.EqType.CONTINUOUS, false);

    // update record children
    for var in new_vars_recd loop
      BackendDAE.lowerRecordChildren(var, VarData.getVariables(varData));
    end for;

    // dump if flag is set
    if Flags.isSet(Flags.DUMP_CSE) then
      print(aliasListToString(UnorderedMap.toList(aux_map), Call_Id.toString, Call_Aux.toString, "Sliced State"));
    end if;
  end introduceSlicedStateAlias;

  uniontype Call_Id
    "key for UnorderedMap.
    used to uniquely identify a function call"
    record CALL_ID
      Expression call;
      Iterator iter;
      // ToDo: instead of skipping when and if, one could collect these conditions
      //    and create the function call equations with them.
      // Note: update hashing, isEqual and take into account that there can be
      //    elseif/elsewhen which need to be chained
      // Option<Expression> when_condition
      // Option<Expression> if_condition
    end CALL_ID;

    function toString
      input Call_Id id;
      output String str;
    algorithm
      str := if not Iterator.isEmpty(id.iter) then " [" + Iterator.toString(id.iter) + "]" else "";
      str := Expression.toString(id.call) + str;
    end toString;

    function hash
      "just hashes the id based on its string representation"
      input Call_Id id;
      output Integer hash;
    algorithm
      hash := stringHashDjb2(toString(id));
    end hash;

    function isEqual
      input Call_Id id1;
      input Call_Id id2;
      output Boolean b;
    algorithm
      // the type is compared as well, e.g. identity(2) can be Integer or Real
      b := Expression.isEqual(id1.call, id2.call) and Type.isEqual(Expression.typeOf(id1.call), Expression.typeOf(id2.call))
        and Iterator.isEqual(id1.iter, id2.iter);
    end isEqual;
  end Call_Id;

  uniontype Call_Aux
    "value for UnorderedMap.
    represents the auxilliary variable that will be created and has
    the equation kind for auxilliary equation."
    record CALL_AUX
      Expression replacer;
      EquationKind kind;
      Boolean parsed;
    end CALL_AUX;

    function toString
      input Call_Aux aux;
      output String str = Expression.toString(aux.replacer);
    end toString;

    function getVars
      input Call_Aux aux;
      output list<Pointer<Variable>> vars = getVarsExp(aux.replacer);
    protected
      function getVarsExp
        input Expression exp;
        output list<Pointer<Variable>> vars;
      algorithm
        vars := match exp
          case Expression.CREF(cref = ComponentRef.WILD()) then {};
          case Expression.CREF()    then {BVariable.getVarPointer(exp.cref, sourceInfo())};
          case Expression.TUPLE()   then List.flatten(list(getVarsExp(elem) for elem in exp.elements));
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because function alias auxilliary has a return type that currently cannot be parsed: " + Expression.toString(exp)});
          then fail();
        end match;
      end getVarsExp;
    end getVars;

    function createName
      input Type ty;
      input Iterator iter;
      input Pointer<Integer> aux_index;
      input String aux_name;
      input Boolean init;
      output ComponentRef name;
    protected
      Type new_ty = ty;
      list<Subscript> subs;
    algorithm
      if not Iterator.isEmpty(iter) then
        new_ty    := Type.liftArrayRightList(ty, Iterator.dimensions(iter));
        (_, name) := BVariable.makeAuxVar(aux_name, Pointer.access(aux_index), new_ty, init);
        // add iterators to subscripts of auxilliary variable. fill with WHOLE if necessary
        subs      := Iterator.normalizedSubscripts(iter);
        subs      := Subscript.fillWithWholeLeft(subs, Type.dimensionCount(new_ty));
        name      := ComponentRef.mergeSubscripts(subs, name, true, true);
      else
        (_, name) := BVariable.makeAuxVar(aux_name, Pointer.access(aux_index), new_ty, init);
      end if;
      Pointer.update(aux_index, Pointer.access(aux_index) + 1);
    end createName;
  end Call_Aux;

protected
  function functionAliasTplString
    input tuple<String, String> tpl;
    input Integer max_length;
    output String str;
  algorithm
    str := Util.tuple21(tpl) + " " + StringUtil.repeat(".", max_length - stringLength(Util.tuple21(tpl))) + " " + Util.tuple22(tpl);
  end functionAliasTplString;

  function functionAliasDefault
    extends Module.functionAliasInterface;
  protected
    UnorderedMap<Call_Id, Call_Aux> map = UnorderedMap.new<Call_Aux>(Call_Id.hash, Call_Id.isEqual);
    VariablePointers variables = VarData.getVariables(varData);
    UnorderedSet<VariablePointer> set = UnorderedSet.new(BVariable.hash, BVariable.equalName) "new iterators";
    UnorderedMap<BClock, ComponentRef> clock_map = UnorderedMap.new<ComponentRef>(BClock.hash, BClock.isEqual), infer_map = UnorderedMap.new<ComponentRef>(BClock.hash, BClock.isEqual);
    Pointer<Integer> aux_index = Pointer.create(1);
    list<Pointer<Variable>> new_vars_disc = {}, new_vars_cont = {}, new_vars_init = {}, new_vars_recd = {}, new_vars_clck = {}, new_vars_infr = {};
    list<Pointer<Equation>> new_eqns_disc = {}, new_eqns_cont = {}, new_eqns_init = {}, new_eqns_clck = {}, new_eqns_infr = {};
    list<tuple<Call_Id, Call_Aux>> debug_lst_sim = {}, debug_lst_ini, sim_aliases = {};
  algorithm
    () := match (eqData, varData)
      case (EqData.EQ_DATA_SIM(), VarData.VAR_DATA_SIM()) algorithm
        // first collect all new functions from simulation equations
        eqData.simulation := EquationPointers.map(eqData.simulation,
          function introduceFunctionAliasEquation(map = map, variables = variables, set = set, aux_index = aux_index, eqn_index = eqData.uniqueIndex, init = false));

        // also collect all new functions from removed equations
        eqData.removed := EquationPointers.map(eqData.removed,
          function introduceFunctionAliasEquation(map = map, variables = variables, set = set, aux_index = aux_index, eqn_index = eqData.uniqueIndex, init = false));

        // create new simulation variables and corresponding equations for the function alias
        (new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init) :=
          resolveAux(map, eqData.uniqueIndex, false, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init);

        sim_aliases := UnorderedMap.toList(map);
        if Flags.isSet(Flags.DUMP_CSE) then
          debug_lst_sim := sim_aliases;
        end if;

        // afterwards collect all functions from initial equations
        eqData.initials := EquationPointers.map(eqData.initials,
          function introduceFunctionAliasEquation(map = map, variables = variables, set = set, aux_index = aux_index, eqn_index = eqData.uniqueIndex, init = true));

        // add parameter function alias
        varData.parameters := VariablePointers.mapPtr(varData.parameters,
          function BVariable.mapExp(funcExp = function introduceFunctionAlias(map = map, aux_index = aux_index, iter = Iterator.EMPTY(), init = true, noEvent = false, branch = false),
          mapFunc = Expression.fakeMap));

        // create new initialization variables and corresponding equations for the function alias
        (new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init) :=
          resolveAux(map, eqData.uniqueIndex, true, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init);

        // create clock alias equations
        (new_eqns_clck, new_eqns_infr, new_vars_clck, new_vars_infr, clock_map, infer_map) := addClockedAlias(eqData.simulation, eqData.clocked, eqData.uniqueIndex);
      then ();
      else ();
    end match;

    // add the new variables and equations.
    // Note: inferred clocks are handled as unknowns to properly partition them
    varData := VarData.addTypedList(varData, new_vars_cont, VarData.VarType.ALGEBRAIC);
    varData := VarData.addTypedList(varData, new_vars_disc, VarData.VarType.DISCRETE);
    varData := VarData.addTypedList(varData, new_vars_init, VarData.VarType.PARAMETER);
    varData := VarData.addTypedList(varData, new_vars_recd, VarData.VarType.RECORD);
    varData := VarData.addTypedList(varData, new_vars_clck, VarData.VarType.CLOCK);
    varData := VarData.addTypedList(varData, new_vars_infr, VarData.VarType.DISCRETE);
    varData := VarData.addTypedList(varData, UnorderedSet.toList(set), VarData.VarType.ITERATOR);
    eqData  := EqData.addTypedList(eqData, new_eqns_cont, EqData.EqType.CONTINUOUS, false);
    eqData  := EqData.addTypedList(eqData, new_eqns_disc, EqData.EqType.DISCRETE, false);
    eqData  := EqData.addTypedList(eqData, new_eqns_init, EqData.EqType.INITIAL, false);
    eqData  := EqData.addTypedList(eqData, new_eqns_clck, EqData.EqType.CLOCKED, false);
    eqData  := EqData.addTypedList(eqData, new_eqns_infr, EqData.EqType.DISCRETE, false);

    // update record children
    for var in new_vars_recd loop
      BackendDAE.lowerRecordChildren(var, VarData.getVariables(varData));
    end for;

    // the record children exist now, so the auxiliary variables can get their start values
    for tpl in sim_aliases loop
      addAuxStartValue(Util.tuple21(tpl), Util.tuple22(tpl));
    end for;

    // dump if flag is set
    if Flags.isSet(Flags.DUMP_CSE) then
      // remove sim vars from final map to see whats exclusively initial
      for tpl in debug_lst_sim loop
        UnorderedMap.remove(Util.tuple21(tpl), map);
      end for;
      debug_lst_ini := UnorderedMap.toList(map);
      print(aliasListToString(debug_lst_sim, Call_Id.toString, Call_Aux.toString, "Simulation Function"));
      print(aliasListToString(debug_lst_ini, Call_Id.toString, Call_Aux.toString, "Initial Function"));
      print(aliasListToString(UnorderedMap.toList(clock_map), BClock.toString, ComponentRef.toString, "Clocked Function"));
      print(aliasListToString(UnorderedMap.toList(infer_map), BClock.toString, ComponentRef.toString, "Inferred Clocked Function"));
    end if;
  end functionAliasDefault;

  function functionAliasAfterInline
    "Creates function aliases for the calls that inlining introduced, e.g. the calls in the body of
    an inlined function. The existing aliases are reused for equal calls and their equations are
    kept. Inlining has already split the record equations, so the new ones are split here."
    extends Module.functionAliasInterface;
  protected
    UnorderedMap<Call_Id, Call_Aux> map = UnorderedMap.new<Call_Aux>(Call_Id.hash, Call_Id.isEqual);
    VariablePointers variables = VarData.getVariables(varData);
    UnorderedSet<VariablePointer> set = UnorderedSet.new(BVariable.hash, BVariable.equalName) "new iterators";
    Pointer<Integer> aux_index;
    list<Pointer<Variable>> new_vars_disc = {}, new_vars_cont = {}, new_vars_init = {}, new_vars_recd = {};
    list<Pointer<Equation>> new_eqns_disc = {}, new_eqns_cont = {}, new_eqns_init = {};
    list<tuple<Call_Id, Call_Aux>> new_aliases = {};
    Pointer<list<Pointer<Equation>>> split_eqns = Pointer.create({});
  algorithm
    () := match (eqData, varData)
      case (EqData.EQ_DATA_SIM(), VarData.VAR_DATA_SIM()) algorithm
        aux_index := Pointer.create(maxFunctionAliasIndex(variables) + 1);
        eqData.simulation := EquationPointers.map(eqData.simulation, function collectFunctionAlias(map = map, variables = variables));
        eqData.removed := EquationPointers.map(eqData.removed, function collectFunctionAlias(map = map, variables = variables));
        eqData.initials := EquationPointers.map(eqData.initials, function collectFunctionAlias(map = map, variables = variables));

        eqData.simulation := EquationPointers.map(eqData.simulation,
          function introduceFunctionAliasAfterInline(map = map, variables = variables, set = set, aux_index = aux_index, eqn_index = eqData.uniqueIndex, init = false));
        eqData.removed := EquationPointers.map(eqData.removed,
          function introduceFunctionAliasAfterInline(map = map, variables = variables, set = set, aux_index = aux_index, eqn_index = eqData.uniqueIndex, init = false));
        new_aliases := list(tpl for tpl guard(not isParsed(Util.tuple22(tpl))) in UnorderedMap.toList(map));
        (new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init) :=
          resolveAux(map, eqData.uniqueIndex, false, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init);

        eqData.initials := EquationPointers.map(eqData.initials,
          function introduceFunctionAliasAfterInline(map = map, variables = variables, set = set, aux_index = aux_index, eqn_index = eqData.uniqueIndex, init = true));
        (new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init) :=
          resolveAux(map, eqData.uniqueIndex, true, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, new_eqns_disc, new_eqns_cont, new_eqns_init);
      then ();
      else ();
    end match;

    varData := VarData.addTypedList(varData, new_vars_cont, VarData.VarType.ALGEBRAIC);
    varData := VarData.addTypedList(varData, new_vars_disc, VarData.VarType.DISCRETE);
    varData := VarData.addTypedList(varData, new_vars_init, VarData.VarType.PARAMETER);
    varData := VarData.addTypedList(varData, new_vars_recd, VarData.VarType.RECORD);
    varData := VarData.addTypedList(varData, UnorderedSet.toList(set), VarData.VarType.ITERATOR);
    eqData  := EqData.addTypedList(eqData, new_eqns_cont, EqData.EqType.CONTINUOUS, false);
    eqData  := EqData.addTypedList(eqData, new_eqns_disc, EqData.EqType.DISCRETE, false);
    eqData  := EqData.addTypedList(eqData, new_eqns_init, EqData.EqType.INITIAL, false);

    for var in new_vars_recd loop
      BackendDAE.lowerRecordChildren(var, VarData.getVariables(varData));
    end for;
    for tpl in new_aliases loop
      addAuxStartValue(Util.tuple21(tpl), Util.tuple22(tpl));
    end for;

    // split the new record equations like inlining does for all others
    variables := VarData.getVariables(varData);
    for eqn in List.flatten({new_eqns_cont, new_eqns_disc, new_eqns_init}) loop
      Pointer.update(eqn, Inline.inlineRecordTupleArrayEquation(Pointer.access(eqn), Iterator.EMPTY(), variables, split_eqns, set, EqData.getUniqueIndex(eqData), false));
    end for;
    if not listEmpty(Pointer.access(split_eqns)) then
      eqData := EqData.addUntypedList(eqData, Pointer.access(split_eqns), false);
      eqData := EqData.compress(eqData);
    end if;

    if Flags.isSet(Flags.DUMP_CSE) and not listEmpty(new_aliases) then
      print(aliasListToString(new_aliases, Call_Id.toString, Call_Aux.toString, "Inlined Function"));
    end if;
  end functionAliasAfterInline;

  function isParsed
    input Call_Aux aux;
    output Boolean b = aux.parsed;
  end isParsed;

  function maxFunctionAliasIndex
    "returns the highest index of the function alias variables $FUN_<index>"
    input VariablePointers variables;
    output Integer index = 0;
  protected
    String name;
    Integer prefix_length = stringLength(BVariable.FUNCTION_STR) + 1;
  algorithm
    for var in VariablePointers.toList(variables) loop
      if BVariable.isFunctionAlias(var) then
        name := ComponentRef.firstName(BVariable.getVarName(var));
        try
          index := max(index, stringInt(substring(name, prefix_length + 1, stringLength(name))));
        else
        end try;
      end if;
    end for;
  end maxFunctionAliasIndex;

  function collectFunctionAlias
    "adds the call of an existing function alias equation to the map, so that equal calls reuse it"
    input output Equation eqn;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input VariablePointers variables;
  protected
    Expression lhs, call;
    Iterator iter;
  algorithm
    if isFunctionAliasEquation(eqn) then
      (lhs, call, iter) := functionAliasEquation(eqn, variables);
      UnorderedMap.tryAdd(CALL_ID(call, iter), CALL_AUX(lhs, if Type.isDiscrete(Expression.typeOf(call)) then EquationKind.DISCRETE else EquationKind.CONTINUOUS, true), map);
    end if;
  end collectFunctionAlias;

  function introduceFunctionAliasAfterInline
    "like introduceFunctionAliasEquation, but keeps existing function alias equations and only
    replaces calls in the arguments of their call"
    input output Equation eqn;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set "new iterators";
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eqn_index;
    input Boolean init;
  protected
    Expression call;
  algorithm
    if isFunctionAliasEquation(eqn) then
      (_, call, _) := functionAliasEquation(eqn, variables);
      eqn := mapFunctionAliasArguments(eqn, function introduceFunctionAlias(map = map, aux_index = aux_index, iter = Equation.getForIterator(eqn), init = init, noEvent = Expression.isCallNamed(call, "noEvent"), branch = false));
    else
      eqn := introduceFunctionAliasEquation(eqn, map, variables, set, aux_index, eqn_index, init);
    end if;
  end introduceFunctionAliasAfterInline;

  function isFunctionAliasEquation
    "true for equations created by the function alias, e.g. $FUN_1[i] = f(x[i]),
    also for the field equations inlining splits them into, e.g. $FUN_2.a = g(x).a"
    input Equation eqn;
    output Boolean b;
  algorithm
    b := match eqn
      local
        Equation body;
      case Equation.FOR_EQUATION(body = {body}) then isFunctionAliasEquation(body);
      case Equation.SCALAR_EQUATION() then isFunctionAliasPair(eqn.lhs, eqn.rhs);
      case Equation.ARRAY_EQUATION()  then isFunctionAliasPair(eqn.lhs, eqn.rhs);
      case Equation.RECORD_EQUATION() then isFunctionAliasPair(eqn.lhs, eqn.rhs);
      else false;
    end match;
  end isFunctionAliasEquation;

  function isFunctionAliasPair
    input Expression lhs;
    input Expression rhs;
    output Boolean b;
  algorithm
    b := match (lhs, rhs)
      // also nested fields, e.g. $FUN_1.a.b = ((f(x)).a).b
      case (Expression.CREF(), Expression.RECORD_ELEMENT())
        then ComponentRef.firstName(lhs.cref) == rhs.fieldName and ComponentRef.isCref(ComponentRef.rest(lhs.cref))
          and isFunctionAliasPair(Expression.fromCref(ComponentRef.rest(lhs.cref)), rhs.recordExp);
      case (_, Expression.CALL()) then isFunctionAliasExp(lhs);
      else false;
    end match;
  end isFunctionAliasPair;

  function isFunctionAliasExp
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF(cref = ComponentRef.WILD()) then true;
      case Expression.CREF() then StringUtil.startsWith(ComponentRef.firstName(exp.cref), BVariable.FUNCTION_STR);
      case Expression.TUPLE() then List.all(exp.elements, isFunctionAliasExp);
      else false;
    end match;
  end isFunctionAliasExp;

  function functionAliasEquation
    "returns the alias, the call and the iterator of a function alias equation.
    The alias of a field equation is its record."
    input Equation eqn;
    input VariablePointers variables;
    output Expression lhs;
    output Expression call;
    output Iterator iter = Iterator.EMPTY();
  algorithm
    (lhs, call, iter) := match eqn
      local
        Equation body;
      case Equation.FOR_EQUATION(body = {body}) algorithm
        (lhs, call, _) := functionAliasEquation(body, variables);
      then (lhs, call, eqn.iter);
      case Equation.SCALAR_EQUATION() then (eqn.lhs, eqn.rhs, iter);
      case Equation.ARRAY_EQUATION()  then (eqn.lhs, eqn.rhs, iter);
      case Equation.RECORD_EQUATION() then (eqn.lhs, eqn.rhs, iter);
    end match;
    (lhs, call) := match call
      case Expression.RECORD_ELEMENT() algorithm
        (lhs, call) := fieldAlias(lhs, call);
      then (BackendDAE.lowerComponentReferenceExp(lhs, variables, false), call);
      else (lhs, call);
    end match;
  end functionAliasEquation;

  function fieldAlias
    "returns the record and the call of a field alias, e.g. $FUN_1 and f(x) for $FUN_1.a.b = ((f(x)).a).b"
    input output Expression lhs;
    input output Expression call;
  algorithm
    (lhs, call) := match (lhs, call)
      case (Expression.CREF(), Expression.RECORD_ELEMENT())
        then fieldAlias(Expression.fromCref(ComponentRef.rest(lhs.cref)), call.recordExp);
      else (lhs, call);
    end match;
  end fieldAlias;

  function mapFunctionAliasArguments
    input output Equation eqn;
    input MapFunc func;
    partial function MapFunc
      input output Expression exp;
    end MapFunc;
  algorithm
    eqn := match eqn
      local
        Equation body;
      case Equation.FOR_EQUATION(body = {body}) algorithm
        eqn.body := {mapFunctionAliasArguments(body, func)};
      then eqn;
      case Equation.SCALAR_EQUATION() algorithm eqn.rhs := mapCallArguments(eqn.rhs, func); then eqn;
      case Equation.ARRAY_EQUATION()  algorithm eqn.rhs := mapCallArguments(eqn.rhs, func); then eqn;
      case Equation.RECORD_EQUATION() algorithm eqn.rhs := mapCallArguments(eqn.rhs, func); then eqn;
      else eqn;
    end match;
  end mapFunctionAliasArguments;

  function mapCallArguments
    input output Expression exp;
    input MapFunc func;
    partial function MapFunc
      input output Expression exp;
    end MapFunc;
  algorithm
    exp := match exp
      local
        Call call;
      // the alias of a call in noEvent() is $FUN = noEvent(f(...))
      case Expression.CALL(call = call as Call.TYPED_CALL(arguments = {_})) guard(Expression.isCallNamed(exp, "noEvent")) algorithm
        call.arguments := {mapCallArguments(listHead(call.arguments), func)};
        exp.call := call;
      then exp;
      case Expression.CALL(call = call as Call.TYPED_CALL()) algorithm
        call.arguments := list(func(arg) for arg in call.arguments);
        exp.call := call;
      then exp;
      case Expression.RECORD_ELEMENT() algorithm
        exp.recordExp := mapCallArguments(exp.recordExp, func);
      then exp;
      else exp;
    end match;
  end mapCallArguments;

  function addAuxStartValue
    "The continuous outputs of a function call start at the call itself. The arguments are replaced by their
    start values in the initialization, so a changed start value of an argument also changes the start value here.
    Without it the outputs start at zero, which can make the Jacobian singular at the start (e.g. for products).
    Only calls that can safely be evaluated at the start values are used."
    input Call_Id id;
    input Call_Aux aux;
  algorithm
    if aux.kind == EquationKind.CONTINUOUS and (Iterator.isEmpty(id.iter) or hasPlainIterators(id.iter)) then
      () := match (id.call, aux.replacer)
        local
          Integer i = 0;
          Expression replacer, call_exp;
          list<Expression> elements;

        case (call_exp as Expression.CALL(call = Call.TYPED_CALL()), replacer as Expression.CREF(cref = ComponentRef.CREF()))
          guard(isStartUsefulCall(Call.typedFunction(call_exp.call), call_exp)) algorithm
            setAuxStartValue(BVariable.getVarPointer(replacer.cref, sourceInfo()), iterateStart(id.call, id.iter));
        then ();

        case (call_exp as Expression.CALL(call = Call.TYPED_CALL()), Expression.TUPLE(elements = elements))
          guard(isStartUsefulCall(Call.typedFunction(call_exp.call), call_exp)) algorithm
            for elem in elements loop
              i := i + 1;
              () := match elem
                case Expression.CREF(cref = ComponentRef.CREF())
                  algorithm
                    setAuxStartValue(BVariable.getVarPointer(elem.cref, sourceInfo()), iterateStart(Expression.tupleElement(id.call, i), id.iter));
                then ();
                else ();
              end match;
            end for;
        then ();

        else ();
      end match;
    end if;
  end addAuxStartValue;

  function hasPlainIterators
    "true if all iterators are plain ranges (no mapped array iterators)"
    input Iterator iter;
    output Boolean b;
  protected
    list<Option<Iterator>> maps;
  algorithm
    (_, _, maps) := Iterator.getFrames(iter);
    b := true;
    for map in maps loop
      b := b and isNone(map);
    end for;
  end hasPlainIterators;

  function iterateStart
    "The start value of the full variable of a call inside of a for equation. The dimensions of the
    call result come first, then the iterators: {{call[k] for i1 in r1, i2 in r2} for k in 1:n}.
    Only scalar and vector results, EMPTY() otherwise."
    input output Expression exp;
    input Iterator iter;
  protected
    list<Dimension> dims;
    list<Expression> elements;
    Integer n;
  algorithm
    if not Iterator.isEmpty(iter) then
      dims := Type.arrayDims(Expression.typeOf(exp));
      if listEmpty(dims) then
        exp := iterateScalarStart(exp, iter);
      elseif listLength(dims) == 1 and Dimension.isKnown(listHead(dims)) then
        n := Dimension.size(listHead(dims));
        elements := list(iterateScalarStart(Expression.applySubscripts({Subscript.INDEX(Expression.INTEGER(k))}, exp), iter) for k in 1:n);
        exp := if List.any(elements, Expression.isEmpty) then Expression.EMPTY(Expression.typeOf(exp))
               else Expression.makeExpArray(listArray(elements), Expression.typeOf(listHead(elements)));
      else
        exp := Expression.EMPTY(Expression.typeOf(exp));
      end if;
    end if;
  end iterateStart;

  function iterateScalarStart
    "{{exp for i2 in r2} for i1 in r1} for the iterators {i1, i2}, unrolled with literal iterator values
    (the element crefs have to be simulation variables). EMPTY() for non constant or too big ranges."
    input output Expression exp;
    input Iterator iter;
  protected
    constant Integer max_size = 1000;
    list<ComponentRef> names;
    list<Expression> ranges;
    list<Integer> values;
    list<Expression> elements;
    Integer size = 1;
    Type ty;
  algorithm
    (names, ranges, _) := Iterator.getFrames(iter);
    for tpl in listReverse(List.zip(names, ranges)) loop
      values := rangeValues(Util.tuple22(tpl));
      size := size * listLength(values);
      if listEmpty(values) or size > max_size then
        exp := Expression.EMPTY(Expression.typeOf(exp));
        return;
      end if;
      elements := list(SimplifyExp.simplify(Expression.replaceIterator(exp, ComponentRef.node(Util.tuple21(tpl)), Expression.INTEGER(v))) for v in values);
      ty  := Type.liftArrayLeft(Expression.typeOf(exp), Dimension.fromInteger(listLength(values)));
      exp := Expression.makeArray(ty, listArray(elements));
    end for;
  end iterateScalarStart;

  function rangeValues
    "the values of a constant integer range, empty otherwise"
    input Expression range;
    output list<Integer> values = {};
  algorithm
    values := match range
      local
        Integer start, step, stop;
      case Expression.RANGE(start = Expression.INTEGER(start), step = NONE(), stop = Expression.INTEGER(stop))
        then List.intRange2(start, stop);
      case Expression.RANGE(start = Expression.INTEGER(start), step = SOME(Expression.INTEGER(step)), stop = Expression.INTEGER(stop))
        guard(step <> 0) then list(i for i in start:step:stop);
      else {};
    end match;
  end rangeValues;

  function setAuxStartValue
    "sets the start value of a real variable (or all real children of a record, also of nested records) to the expression"
    input Pointer<Variable> var_ptr;
    input Expression exp;
  protected
    list<Pointer<Variable>> children = BVariable.getRecordChildren(var_ptr);
    Variable var;
  algorithm
    if listEmpty(children) then
      var := Pointer.access(var_ptr);
      // keep a start value inherited from the function output declaration.
      // arrays (e.g. the outputs of calls in for equations) need a start value of the same size
      if Type.isReal(Type.arrayElementType(Variable.typeOf(var))) and not BVariable.isRecord(var_ptr)
         and not Expression.isEmpty(exp)
         and (not BVariable.isArray(var_ptr) or Type.isEqual(Variable.typeOf(var), Expression.typeOf(exp)))
         and isNone(BVariable.getStartAttribute(var_ptr)) then
        Pointer.update(var_ptr, BVariable.setStartAttribute(var, exp));
      end if;
    elseif not Expression.isEmpty(exp) then
      for child in children loop
        var := Pointer.access(child);
        if BVariable.isRecord(child) or Type.isReal(Type.arrayElementType(Variable.typeOf(var))) then
          setAuxStartValue(child, Expression.recordElement(ComponentRef.firstName(var.name), exp));
        end if;
      end for;
    end if;
  end setAuxStartValue;

  function isStartUsefulCall
    "of the builtin functions only those defined for all arguments, e.g. not sqrt or log, and only
    if an argument has a start value"
    input Function fn;
    input Expression call_exp;
    output Boolean b;
  algorithm
    if Function.isBuiltin(fn) then
      b := listMember(AbsynUtil.pathString(Function.nameConsiderBuiltin(fn)),
        {"sin", "cos", "tan", "atan", "atan2", "sinh", "cosh", "tanh", "exp", "abs", "sign", "min", "max"})
        and Expression.contains(call_exp, hasStartAttribute);
    else
      b := isStartSafeFunction(fn, 0);
    end if;
  end isStartUsefulCall;

  function hasStartAttribute
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF(cref = ComponentRef.CREF()) guard InstNode.isVar(ComponentRef.node(exp.cref))
        then isSome(BVariable.getStartAttribute(BVariable.getVarPointer(exp.cref, sourceInfo())));
      else false;
    end match;
  end hasStartAttribute;

  function isStartSafeFunction
    "A function can be evaluated at the start values of its arguments if it can not fail: no asserts or terminates,
    not impure or external, and all functions it calls are safe as well."
    input Function fn;
    input Integer depth;
    output Boolean safe;
  protected
    list<Statement> body;
    Pointer<Boolean> unsafe;
  algorithm
    if Function.isBuiltin(fn) or Function.isDefaultRecordConstructor(fn) then
      safe := true;
    elseif depth > 4 or Function.isExternal(fn) or Function.isImpure(fn) then
      safe := false;
    else
      body   := Function.getBody(fn);
      unsafe := Pointer.create(List.any(body, function Statement.contains(fn = isUnsafeStatement)));
      if not Pointer.access(unsafe) then
        Statement.applyExpList(body, function markUnsafeCalls(unsafe = unsafe, depth = depth));
      end if;
      safe := not Pointer.access(unsafe);
    end if;
  end isStartSafeFunction;

  function isUnsafeStatement
    input Statement stmt;
    output Boolean b;
  algorithm
    b := match stmt
      case Statement.ASSERT()     then true;
      case Statement.TERMINATE()  then true;
      else false;
    end match;
  end isUnsafeStatement;

  function markUnsafeCalls
    input Expression exp;
    input Pointer<Boolean> unsafe;
    input Integer depth;
  algorithm
    if not Pointer.access(unsafe) and Expression.contains(exp, function isUnsafeCallExp(depth = depth)) then
      Pointer.update(unsafe, true);
    end if;
  end markUnsafeCalls;

  function isUnsafeCallExp
    input Expression exp;
    input Integer depth;
    output Boolean b;
  algorithm
    b := match exp
      local
        Function fn;
      // the generated code asserts on divisions by zero and on the domain of sqrt and log
      case Expression.BINARY(operator = Operator.OPERATOR(op = NFOperator.Op.DIV))              then not Expression.isLiteral(exp.exp2);
      case Expression.BINARY(operator = Operator.OPERATOR(op = NFOperator.Op.DIV_EW))           then not Expression.isLiteral(exp.exp2);
      case Expression.BINARY(operator = Operator.OPERATOR(op = NFOperator.Op.DIV_SCALAR_ARRAY)) then not Expression.isLiteral(exp.exp2);
      case Expression.BINARY(operator = Operator.OPERATOR(op = NFOperator.Op.DIV_ARRAY_SCALAR)) then not Expression.isLiteral(exp.exp2);
      case Expression.CALL(call = Call.TYPED_CALL()) algorithm
        fn := Call.typedFunction(exp.call);
      then if Function.isBuiltin(fn) then List.contains({"sqrt", "log", "log10"}, AbsynUtil.pathLastIdent(Function.name(fn)), stringEq)
           else not isStartSafeFunction(fn, depth + 1);
      else false;
    end match;
  end isUnsafeCallExp;

  function aliasListToString<T1, T2>
    input list<tuple<T1, T2>> aux_lst;
    input idToString func1;
    input auxToString func2;
    input String name;
    output String str;
  protected
    list<tuple<String, String>> str_lst;
    Integer max_length;
    partial function idToString<T1>
      input T1 t1;
      output String str;
    end idToString;
    partial function auxToString<T2>
      input T2 t2;
      output String str;
    end auxToString;
  algorithm
      str := StringUtil.headline_3(name + " Alias");
      if listEmpty(aux_lst) then
        str := str + "  <no alias>\n\n";
      else
        str_lst := list((func2(Util.tuple22(tpl)), func1(Util.tuple21(tpl))) for tpl in aux_lst);
        max_length := max(stringLength(Util.tuple21(tpl)) for tpl in str_lst) + 3;
        str := str + List.toStringCustom(str_lst, function functionAliasTplString(max_length = max_length), "", "  ", "\n  ", "\n\n");
      end if;
  end aliasListToString;

  function resolveAux
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Pointer<Integer> eq_index;
    input Boolean init;
    input output list<Pointer<Variable>> new_vars_disc;
    input output list<Pointer<Variable>> new_vars_cont;
    input output list<Pointer<Variable>> new_vars_init;
    input output list<Pointer<Variable>> new_vars_recd;
    input output list<Pointer<Equation>> new_eqns_disc;
    input output list<Pointer<Equation>> new_eqns_cont;
    input output list<Pointer<Equation>> new_eqns_init;
  protected
    Call_Id id;
    Call_Aux aux;
    Boolean disc;
    Pointer<Equation> new_eqn;
    list<Pointer<Variable>> new_vars;
  algorithm
    // create new simulation variables and corresponding equations for the function alias
    for tpl in listReverse(UnorderedMap.toList(map)) loop
      (id, aux) := tpl;
      // only create new var and eqn if there is not already parsed
      if not aux.parsed then
        new_vars  := Call_Aux.getVars(aux);
        disc      := true;

        // categorize all aux variables
        for new_var in new_vars loop
          (disc, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd) := addAuxVar(new_var, disc, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, init);
        end for;

        // if any of the created variables is continuous, so is the equation
        new_eqn := Equation.makeAssignment(aux.replacer, id.call, eq_index, "AUX", id.iter, EquationAttributes.default(aux.kind, init));
        if init then
          new_eqns_init := new_eqn :: new_eqns_init;
        elseif disc then
          new_eqns_disc := new_eqn :: new_eqns_disc;
        else
          new_eqns_cont := new_eqn :: new_eqns_cont;
        end if;

        aux.parsed := true;
        UnorderedMap.add(id, aux, map);
      end if;
    end for;
  end resolveAux;

  function introduceFunctionAliasEquation
    "creates auxilliary variables for all not inlineable function calls in the equation"
    input output Equation eqn;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set "new iterators";
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eqn_index;
    input Boolean init;
  protected
    Iterator iter;
    type Depth = enumeration(FULL, CONDITION, STOP);
    Depth depth;
  algorithm
    // inline trivial array constructors first
    eqn := Inline.inlineArrayConstructorSingle(eqn, Iterator.EMPTY(), variables, set, eqn_index);

    // get iterator and determine if it needs to be checked further
    (iter, depth) := match eqn
      local
        Equation body;
      case Equation.FOR_EQUATION(body = {body}) then (eqn.iter, if Equation.isWhenEquation(Pointer.create(body))
                                                                or Equation.isIfEquation(Pointer.create(body))
                                                                then Depth.CONDITION else Depth.FULL);
      case Equation.WHEN_EQUATION()             then (Iterator.EMPTY(), Depth.CONDITION);
      case Equation.IF_EQUATION()               then (Iterator.EMPTY(), Depth.CONDITION);
      case Equation.ALGORITHM()                 then (Iterator.EMPTY(), Depth.STOP);
                                                else (Iterator.EMPTY(), Depth.FULL);
    end match;

    // do the function alias replacement
    if depth == Depth.FULL then
      eqn := Equation.map(eqn, function introduceFunctionAlias(map = map, aux_index = aux_index, iter = iter, init = init, noEvent = false, branch = false), NONE(), Expression.fakeMap);
    elseif depth == Depth.CONDITION then
      eqn := Equation.mapCondition(eqn, function introduceFunctionAlias(map = map, aux_index = aux_index, iter = iter, init = init, noEvent = false, branch = false), NONE(), Expression.fakeMap);
    end if;
  end introduceFunctionAliasEquation;

  function introduceFunctionAlias
    "checks if an expression is a function call and replaces it with auxilliary if not inlinable
    map with Equation.map() or Expression.map()
    ToDo: also exclude special functions der(), pre(), ..."
    input output Expression exp;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Pointer<Integer> aux_index;
    input Iterator iter;
    input Boolean init;
    input Boolean noEvent = false "inside of noEvent(): the alias equations get it too";
    input Boolean branch = false "inside an if-expression branch: the alias equations would be evaluated unconditionally";
  protected
    Iterator deep_iter;
    Boolean deep_noEvent = noEvent or Expression.isCallNamed(exp, "noEvent");
  algorithm
    // add local iterators to deep recursion
    deep_iter := match exp
      case Expression.CALL() then Iterator.expand(iter, exp.call);
      else iter;
    end match;
    exp := match exp
      case Expression.IF() guard(not branch) algorithm
        exp.condition   := introduceFunctionAlias(exp.condition, map, aux_index, deep_iter, init, deep_noEvent);
        exp.trueBranch  := introduceFunctionAlias(exp.trueBranch, map, aux_index, deep_iter, init, deep_noEvent, true);
        exp.falseBranch := introduceFunctionAlias(exp.falseBranch, map, aux_index, deep_iter, init, deep_noEvent, true);
      then exp;
      else Expression.mapShallow(exp, function introduceFunctionAlias(map = map, aux_index = aux_index, iter = deep_iter, init = init, noEvent = deep_noEvent, branch = branch));
    end match;

    // use the original iterator for local analysis
    exp := match exp
      local
        Call call;
        Expression new_exp, sub_exp;

      case Expression.CALL() guard(checkCallReplacement(exp.call) and (not branch or forceReplacement(Call.typedFunction(exp.call))))
        then introduceAlias(wrapNoEvent(exp, noEvent), map, aux_index, NBVariable.FUNCTION_STR, iter, init);

      // create alias for array constructors as arguments to functions
      case new_exp as Expression.CALL(call = call as Call.TYPED_CALL()) algorithm
        call.arguments  := list(Expression.map(arg, function introduceArrayConstructorAlias(map = map, aux_index = aux_index, iter = iter, init = init, noEvent = deep_noEvent)) for arg in call.arguments);
        new_exp.call    := call;
      then new_exp;

      // create alias for array constructors in multaries and binaries
      // Note: do not map! only replace top lvl constructors
      case Expression.MULTARY() algorithm
        exp.arguments     := list(introduceArrayConstructorAlias(arg, map, aux_index, iter, init, noEvent) for arg in exp.arguments);
        exp.inv_arguments := list(introduceArrayConstructorAlias(arg, map, aux_index, iter, init, noEvent) for arg in exp.inv_arguments);
      then exp;
      case Expression.BINARY() algorithm
        exp.exp1 := introduceArrayConstructorAlias(exp.exp1, map, aux_index, iter, init, noEvent);
        exp.exp2 := introduceArrayConstructorAlias(exp.exp2, map, aux_index, iter, init, noEvent);
      then exp;

      // remove tuple expressions that occur when using a function only for one output
      // y = fun(x)[1] where fun() has multiple outputs
      // we create y = ($FUN1, $FUN2)[1] and simplify to y = $FUN1
      case Expression.TUPLE_ELEMENT(tupleExp = sub_exp as Expression.TUPLE()) algorithm
        if exp.index > listLength(sub_exp.elements) then
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed to get subscripted tuple element: " + Expression.toString(exp)});
          fail();
        else
          new_exp := listGet(sub_exp.elements, exp.index);
        end if;
      then new_exp;

      // let t = ($FUN1, $FUN2) in (t[1], Real(t[2])) => ($FUN1, Real($FUN2))
      case Expression.LET(binding = Expression.TUPLE()) then SimplifyExp.simplifyLet(exp);

      // do nothing if not function call or inlineable
      else exp;
    end match;
  end introduceFunctionAlias;

  function introduceArrayConstructorAlias
    "introduces alias variables for array constructor and reduction calls"
    input output Expression exp;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Pointer<Integer> aux_index;
    input Iterator iter;
    input Boolean init;
    input Boolean noEvent = false;
  algorithm
    exp := match exp
      case Expression.CALL(call = Call.TYPED_ARRAY_CONSTRUCTOR()) then introduceAlias(wrapNoEvent(exp, noEvent), map, aux_index,  NBVariable.FUNCTION_STR, iter, init);
      case Expression.CALL(call = Call.TYPED_REDUCTION()) then introduceAlias(wrapNoEvent(exp, noEvent), map, aux_index,  NBVariable.FUNCTION_STR, iter, init);
      else exp;
    end match;
  end introduceArrayConstructorAlias;

  function wrapNoEvent
    input output Expression exp;
    input Boolean noEvent;
  algorithm
    if noEvent then
      exp := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.NO_EVENT, {exp}, Expression.variability(exp),
        NFPrefixes.Purity.PURE, Expression.typeOf(exp)));
    end if;
  end wrapNoEvent;

  function introduceAliasCrefConditional
    "introduces alias variables for crefs, only if they are in the set"
    input output Expression exp;
    input UnorderedSet<ComponentRef> set;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Pointer<Integer> aux_index;
    input Iterator iter;
    input Boolean init;
  algorithm
    exp := match exp
      local
        Expression alias;
      case Expression.CREF() guard(UnorderedSet.contains(ComponentRef.stripSubscriptsAll(exp.cref), set)) algorithm
        alias := introduceAlias(exp, map, aux_index,  NBVariable.STATE_ALIAS_STR, iter, init);
        setSliceStart(alias, exp.cref, iter);
      then alias;
      else exp;
    end match;
  end introduceAliasCrefConditional;

  function setSliceStart
    "Gives the alias variable of a part of a variable the start value of this part."
    input Expression alias;
    input ComponentRef source;
    input Iterator iter;
  protected
    Pointer<Variable> alias_ptr, source_ptr = BVariable.getVarPointer(source, sourceInfo());
    Option<Expression> start = BVariable.getStartAttribute(source_ptr);
    Expression exp;
    InstNode node;
    ComponentRef name;
    Expression range, node_exp;
    list<tuple<InstNode, Expression>> iters = {};
    UnorderedMap<ComponentRef, Expression> repl = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    list<Dimension> dims;
    list<ComponentRef> names;
    list<Expression> ranges;
    list<Option<Iterator>> maps;
  algorithm
    alias_ptr := match alias
      case Expression.CREF() then BVariable.getVarPointer(alias.cref, sourceInfo());
      else source_ptr;
    end match;
    if isNone(start) or isSome(BVariable.getStartAttribute(alias_ptr)) then
      return;
    end if;

    exp := BVariable.startElement(ComponentRef.subscriptsAllFlat(source), Util.getOption(start), Variable.typeOf(Pointer.access(source_ptr)));
    if Expression.isEmpty(exp) then
      return;
    end if;

    // the dimensions of the alias are those of the part and then those of the iterators
    dims := Type.arrayDims(Expression.typeOf(exp));
    for dim in dims loop
      node  := InstNode.newUniqueIterator(sourceInfo());
      iters := (node, Expression.RANGE(Type.ARRAY(Type.INTEGER(), {dim}), Expression.INTEGER(1), NONE(), Dimension.sizeExp(dim))) :: iters;
      exp   := Expression.applySubscript(Subscript.INDEX(Expression.CREF(Type.INTEGER(), ComponentRef.makeIterator(node, Type.INTEGER()))), exp);
    end for;
    if not Iterator.isEmpty(iter) then
      (names, ranges, maps) := Iterator.getFrames(iter);
      for frame in filterFrames(Expression.fromCref(source), names, ranges, maps) loop
        (name, range, _) := frame;
        node      := InstNode.newUniqueIterator(sourceInfo());
        node_exp  := Expression.CREF(Type.INTEGER(), ComponentRef.makeIterator(node, Type.INTEGER()));
        UnorderedMap.add(name, node_exp, repl);
        iters     := (node, range) :: iters;
        dims      := listAppend(dims, Type.arrayDims(Expression.typeOf(range)));
      end for;
      exp := Expression.map(exp, function Replacements.applySimpleExp(replacements = repl));
    end if;

    if not listEmpty(iters) then
      exp := Expression.CALL(Call.TYPED_ARRAY_CONSTRUCTOR(Type.liftArrayLeftList(Expression.typeOf(exp), dims),
        NFPrefixes.Variability.PARAMETER, NFPrefixes.Purity.PURE, exp, iters));
    end if;
    Pointer.update(alias_ptr, BVariable.setStartAttribute(Pointer.access(alias_ptr), SimplifyExp.simplify(exp), true));
  end setSliceStart;

  function introduceAlias
    "introduces alias variables for any expression.
    Extra handling for cat() and promotion() calls."
    input output Expression exp;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Pointer<Integer> aux_index;
    input String aux_name;
    input Iterator iter;
    input Boolean init;
  protected
    list<ComponentRef> names;
    list<Expression> ranges;
    list<Option<Iterator>> maps;
    Iterator new_iter;
    Call_Id id;
    ComponentRef name;
    Type ty;
    Call_Aux aux;
    Option<Call_Aux> aux_opt;
    list<Expression> tpl_lst;
  algorithm
    // strip nested iterator for the iterators that actually occure in the function call
    if not Iterator.isEmpty(iter) then
      (names, ranges, maps) := Iterator.getFrames(iter);
      new_iter := Iterator.fromFrames(filterFrames(exp, names, ranges, maps));
    else
      new_iter := iter;
    end if;

    // check if call id already exists in the map
    id      := CALL_ID(exp, new_iter);
    aux_opt := UnorderedMap.get(id, map);
    if isSome(aux_opt) then
      aux := Util.getOption(aux_opt);
      exp := aux.replacer;
    else
      // create auxilliary variables for each cat call argument as well (needed for inline)
      (exp, aux_opt) := match exp
        local
          Call call;
          Expression arg1, arg2;

        case Expression.CALL(call = call as Call.TYPED_CALL()) algorithm
          () := match (Call.functionName(call), call.arguments)
            case (Absyn.IDENT(name = "cat"), _) algorithm
              call.arguments  := listHead(call.arguments) :: list(if Expression.isLiteral(arg) or Expression.isCref(arg) then arg
                else introduceAlias(arg, map, aux_index, aux_name, iter, init) for arg in listRest(call.arguments));
              exp.call        := call;
              id              := CALL_ID(exp, new_iter);
              // double check if after replacing cat() call arguments the ID already exists
              aux_opt         := UnorderedMap.get(id, map);
            then ();

            case (Absyn.IDENT(name = "promote"), {arg1, arg2}) algorithm
              call.arguments  := {if Expression.isLiteral(arg1) or Expression.isCref(arg1) then arg1
                else introduceAlias(arg1, map, aux_index, aux_name, iter, init), arg2};
              exp.call        := call;
              id              := CALL_ID(exp, new_iter);
              // double check if after replacing promote() call arguments the ID already exists
              aux_opt         := UnorderedMap.get(id, map);
            then ();

            else ();
          end match;
        then (exp, aux_opt);
        else (exp, aux_opt);
      end match;

      // for initial systems create parameters, otherwise use type to determine variable kind
      ty := Expression.typeOf(exp);
      exp := match (aux_opt, ty)
        case (SOME(aux), _) then aux.replacer;
        case (_, Type.TUPLE()) algorithm
          names   := list(Call_Aux.createName(sub_ty, new_iter, aux_index, aux_name, init) for sub_ty in ty.types);
          tpl_lst := list(if ComponentRef.size(cref, true) == 0 then Expression.fromCref(ComponentRef.WILD()) else Expression.fromCref(cref) for cref in names);
        then Expression.TUPLE(ty, tpl_lst);
        else algorithm
          name := Call_Aux.createName(ty, new_iter, aux_index, aux_name, init);
        then Expression.fromCref(name);
      end match;

      if isNone(aux_opt) then
        // create auxilliary and add to map if there was none before
        aux := CALL_AUX(exp, if Type.isDiscrete(ty) then EquationKind.DISCRETE else EquationKind.CONTINUOUS, false);
        UnorderedMap.add(id, aux, map);
      end if;
    end if;
  end introduceAlias;

  function checkCallReplacement
    "returns true if the call should be replaced"
    input Call call;
    output Boolean b;
  protected
    Function fn = Call.typedFunction(call);
    Type ty = Call.typeOf(call);
  algorithm
    // an empty array result has no elements to solve for, the call stays where it is used.
    // an inlined function body can have calls of unknown size, e.g. Real[:], they get no alias variable
    b := not Type.isEmptyArray(ty) and List.all(Type.arrayDims(ty), function Dimension.isKnown(allowExp = true))
      and (forceReplacement(fn) or not (Function.isSpecialBuiltin(fn) or replaceException(fn)));
  end checkCallReplacement;

  function forceReplacement
    "returns true if the call has to be force replaced without exception"
    input Function fn;
    output Boolean b;
  algorithm
    b := match AbsynUtil.pathFirstIdent(Function.nameConsiderBuiltin(fn))
      case "cat" then true;
      case "terminal" then true;
      else false;
    end match;
  end forceReplacement;

  function replaceException
    "returns true if this call should not be replaced"
    input Function fn;
    output Boolean b;
  protected
    Absyn.Path path;
  algorithm
    // do not replace record constructors that are inlined
    if Function.isDefaultRecordConstructor(fn)
    or (Function.isNonDefaultRecordConstructor(fn) and isSome(FrontendInline.getConstructorRecord(fn)))
    // do not replace impure functions
    or Function.isImpure(fn)
    // do not replace functions with no output
    or listEmpty(fn.outputs) then
      b := true;
      return;
    end if;
    if not Function.isBuiltin(fn) then
      b := false;
    else
      path := Function.nameConsiderBuiltin(fn);
      if not AbsynUtil.pathIsIdent(path) then
        b := false;
      else
        b := match AbsynUtil.pathFirstIdent(path)
          // functions that trigger events, an alias would lose a surrounding noEvent()
          case "integer" then true;
          case "floor" then true;
          case "ceil" then true;
          case "div" then true;
          case "mod" then true;
          case "rem" then true;
          case "String" then true;
          case "$OMC$PositiveMax" then true;
          case "$OMC$inStreamDiv" then true;
          else false;
        end match;
      end if;
    end if;
  end replaceException;

  function filterFrames
    "filters the list of frames for all iterators that occure in exp"
    input Expression exp;
    input list<ComponentRef> names;
    input list<Expression> ranges;
    input list<Option<Iterator>> maps;
    output list<tuple<ComponentRef, Expression, Option<Iterator>>> frames;
  protected
    type FrameTuple = tuple<Expression, Option<Iterator>>;
    UnorderedMap<ComponentRef, FrameTuple> frame_map  = UnorderedMap.new<FrameTuple>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, FrameTuple> new_map    = UnorderedMap.new<FrameTuple>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, ComponentRef> sub_map  = UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);

    function collectFrames
      input output Expression exp;
      input UnorderedMap<ComponentRef, FrameTuple> frame_map;
      input UnorderedMap<ComponentRef, FrameTuple> new_map;
      input UnorderedMap<ComponentRef, ComponentRef> sub_map;
    algorithm
      () := match exp
        local
          FrameTuple frame_tpl;
          ComponentRef parent;

        // check if the cref is an iterator
        case Expression.CREF() algorithm
          () := match UnorderedMap.get(exp.cref, frame_map)
            case SOME(frame_tpl) algorithm
              // add to new map
              UnorderedMap.add(exp.cref, frame_tpl, new_map);
            then ();

            // if not, check if it has a parent in the sub_map
            else algorithm
              () := match UnorderedMap.get(exp.cref, sub_map)
                // check if the parent is an iterator (should always be)
                case SOME(parent) algorithm
                  () := match UnorderedMap.get(parent, frame_map)
                    case SOME(frame_tpl) algorithm
                      // add parent to new map
                      UnorderedMap.add(parent, frame_tpl, new_map);
                    then ();
                    else ();
                  end match;
                then ();
                else ();
              end match;
            then ();
          end match;
        then ();
        else ();
      end match;
    end collectFrames;

    ComponentRef name;
    Expression range;
    Option<Iterator> map;
    list<ComponentRef> n = names, local_n;
    list<Expression> r = ranges;
    list<Option<Iterator>> m = maps;
  algorithm
    // iterate over all iterators
    while not listEmpty(n) loop
      // getting the name, range and map
      name  :: n := n;
      range :: r := r;
      map   :: m := m;
      // add the name range and map to the frame_map
      UnorderedMap.add(name, (range, map), frame_map);
      // if there is a sub map add it to the sub_map... mapper
      if isSome(map) then
        (local_n, _, _) := Iterator.getFrames(Util.getOption(map));
        for cref in local_n loop
          UnorderedMap.add(cref, name, sub_map);
        end for;
      end if;
    end while;

    Expression.map(exp, function collectFrames(frame_map = frame_map, new_map = new_map, sub_map = sub_map));
    n := UnorderedMap.keyList(new_map);
    (r, m) := List.unzip(UnorderedMap.valueList(new_map));
    frames := List.zip3(n, r, m);
  end filterFrames;

  function addAuxVar
    "add the aux var to the correct list and potentially resolve records properly"
    input Pointer<Variable> new_var;
    input output Boolean disc;
    input output list<Pointer<Variable>> new_vars_disc;
    input output list<Pointer<Variable>> new_vars_cont;
    input output list<Pointer<Variable>> new_vars_init;
    input output list<Pointer<Variable>> new_vars_recd;
    input Boolean init;
  protected
    list<Variable> children;
  algorithm
    if BVariable.isRecord(new_var) then
      new_vars_recd := new_var :: new_vars_recd;
      // create record element variables (ignore first output since its the variable itself)
      _ :: children := Variable.expandChildren(Pointer.access(new_var), addDimensions = false);
      for child in children loop
        (disc, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd) := addAuxVar(BVariable.makeVarPtr(child, child.name), disc, new_vars_disc, new_vars_cont, new_vars_init, new_vars_recd, init);
      end for;
    elseif init then
      new_vars_init := BVariable.setFixed(new_var, false) :: new_vars_init;
    elseif BVariable.isContinuous(new_var, false) then
      disc := false;
      new_vars_cont := new_var :: new_vars_cont;
    else
      new_vars_disc := new_var :: new_vars_disc;
    end if;
  end addAuxVar;

  function addClockedAlias
    "add clocked alias equations and variables
    Note: inferred clocks are handled as unknowns for partitioning"
    input EquationPointers equations;
    input EquationPointers clocked;
    input Pointer<Integer> eqn_idx;
    output list<Pointer<Equation>> clock_eqns = {};
    output list<Pointer<Equation>> infer_eqns = {};
    output list<Pointer<Variable>> clock_vars;
    output list<Pointer<Variable>> infer_vars;
    output UnorderedMap<BClock, ComponentRef> clck_coll = UnorderedMap.new<ComponentRef>(BClock.hash, BClock.isEqual);
    output UnorderedMap<BClock, ComponentRef> infr_coll = UnorderedMap.new<ComponentRef>(BClock.hash, BClock.isEqual);
  protected
    Pointer<list<Pointer<Variable>>> new_clocks = Pointer.create({});
    Pointer<list<Pointer<Variable>>> new_infers = Pointer.create({});
    Pointer<Integer> idx = Pointer.create(0);
    BClock clock;
    ComponentRef clock_name;
  algorithm
    EquationPointers.map(equations, function Partitioning.extractClocksEqn(
      clck_coll = clck_coll, infr_coll = infr_coll, new_clocks = new_clocks, new_infers = new_infers, idx = idx));
    EquationPointers.map(clocked, function Partitioning.extractClocksConversionEqn(
      clck_coll = clck_coll, infr_coll = infr_coll, new_clocks = new_clocks, new_infers = new_infers, idx = idx));

    // create clocks
    clock_vars := Pointer.access(new_clocks);
    for tpl in UnorderedMap.toList(clck_coll) loop
      (clock, clock_name) := tpl;
      clock_eqns := Equation.makeAssignment(Expression.fromCref(clock_name), BClock.toExp(clock), eqn_idx, "AUX", Iterator.EMPTY(), EquationAttributes.default(EquationKind.CLOCKED, false)) :: clock_eqns;
    end for;

    // create inferred clocks
    infer_vars := Pointer.access(new_infers);
    for tpl in UnorderedMap.toList(infr_coll) loop
      (clock, clock_name) := tpl;
      infer_eqns := Equation.makeAssignment(Expression.fromCref(clock_name), BClock.toExp(clock), eqn_idx, "AUX", Iterator.EMPTY(), EquationAttributes.default(EquationKind.CLOCKED, false)) :: infer_eqns;
    end for;
  end addClockedAlias;

  // type for slice collection
  type Indices = UnorderedSet<Integer>;

  function collectSlicedStatesAliasEquation
    "helper function to map equations for sliced state collection"
    input output Equation eqn;
    input UnorderedMap<ComponentRef,Indices> map;
  protected
    Iterator iter = Equation.getForIterator(eqn);
  algorithm
    Equation.map(eqn, function collectSlicedStatesAlias(iter = iter, map = map), NONE(), Expression.fakeMap);
  end collectSlicedStatesAliasEquation;

  function collectSlicedStatesAlias
    "check cref in a der() call for full access of the variable.
    if its not fully accessing the variable, add it to the slice map."
    input output Expression exp;
    input Iterator iter;
    input UnorderedMap<ComponentRef,Indices> map;
  algorithm
    exp := match exp
      local
        Integer iter_size, cref_size, var_size;
        Expression arg;
        UnorderedSet<ComponentRef> call_crefs;
        ComponentRef stripped_cref;
        UnorderedSet<Integer> indices;
        list<ComponentRef> names;
        list<Expression> ranges;
        list<Option<Iterator>> maps;

      // derivative
      case Expression.CALL(call = Call.TYPED_CALL(fn = Function.FUNCTION(path = Absyn.IDENT(name = "der")), arguments = {arg})) algorithm
        // get the iterator size
        iter_size := Iterator.size(iter, true);
        // collect all crefs in the call
        call_crefs := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        Slice.filterExp(arg, function Slice.getContinuous(init = false), call_crefs);
        for cref in UnorderedSet.toList(call_crefs) loop
          cref_size := Type.sizeOf(ComponentRef.getSubscriptedType(cref), true);
          var_size  := BVariable.size(BVariable.getVarPointer(cref, sourceInfo()), true);
          // if the cref does not represent the full variable it has to be collected as it might cause a sliced state
          if var_size <> cref_size * iter_size then
            stripped_cref         := ComponentRef.stripSubscriptsAll(cref);
            indices               := UnorderedMap.getOrDefault(stripped_cref, map, UnorderedSet.new(Util.id, intEq));
            (names, ranges, maps) := Iterator.getFrames(iter);
            // get all the local indices (start index = 0) and collect with potential previous indices
            for index in Slice.getCrefInFrameIndicesLocal(cref, stripped_cref, List.zip3(names, ranges, maps), 0, true) loop
              UnorderedSet.add(index, indices);
            end for;
            UnorderedMap.add(stripped_cref, indices, map);
          end if;
        end for;
      then exp;

      // array constructor, get the iterators and add them going deeper
      case Expression.CALL(call = Call.TYPED_ARRAY_CONSTRUCTOR()) algorithm
        Expression.mapShallow(exp, function collectSlicedStatesAlias(iter = Iterator.expand(iter, exp.call), map = map));
      then exp;
      case Expression.CALL(call = Call.TYPED_REDUCTION()) algorithm
        Expression.mapShallow(exp, function collectSlicedStatesAlias(iter = Iterator.expand(iter, exp.call), map = map));
      then exp;

      // just map deeper in search for der() calls
      else algorithm
        Expression.mapShallow(exp, function collectSlicedStatesAlias(iter = iter, map = map));
      then exp;
    end match;
  end collectSlicedStatesAlias;

  function getSlicedStatesSet
    "takes the map of states and their sliced indices and returns the set of all states of which the indices are not covering the full state"
    input UnorderedMap<ComponentRef,Indices> map;
    output UnorderedSet<ComponentRef> set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  protected
    ComponentRef state;
    UnorderedSet<Integer> indices;
  algorithm
    for tpl in UnorderedMap.toList(map) loop
      (state, indices) := tpl;
      if BVariable.size(BVariable.getVarPointer(state, sourceInfo()), true) <> UnorderedSet.size(indices) then
        UnorderedSet.add(state, set);
      end if;
    end for;
  end getSlicedStatesSet;

  function introduceSlicedStateAliasEquation
    "creates auxilliary variables for all state slices where the variable is only partially a state"
    input output Equation eqn;
    input UnorderedSet<ComponentRef> set;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Pointer<Integer> aux_index;
  protected
    Iterator iter = Equation.getForIterator(eqn);
  algorithm
    eqn := Equation.map(eqn, function introduceSlicedStateAliasExp(set = set, map = map, iter = iter, aux_index = aux_index), NONE(), Expression.fakeMap);
  end introduceSlicedStateAliasEquation;

  function introduceSlicedStateAliasExp
    "replace component references in der() calls that have been found to be only partially states."
    input output Expression exp;
    input UnorderedSet<ComponentRef> set;
    input UnorderedMap<Call_Id, Call_Aux> map;
    input Iterator iter;
    input Pointer<Integer> aux_index;
  algorithm
    exp := match exp
      local
        Call call;
        Expression arg, new_exp;

      case Expression.CALL(call = call as Call.TYPED_CALL(fn = Function.FUNCTION(path = Absyn.IDENT(name = "der")), arguments = {arg})) algorithm
        call.arguments  := {Expression.map(arg, function introduceAliasCrefConditional(set = set, map = map, iter = iter, aux_index = aux_index, init = false))};
        exp.call        := call;
      then exp;

        // array constructor, get the iterators and add them going deeper
      case Expression.CALL(call = Call.TYPED_ARRAY_CONSTRUCTOR()) algorithm
        new_exp := Expression.mapShallow(exp, function introduceSlicedStateAliasExp(set = set, map = map, iter = Iterator.expand(iter, exp.call), aux_index = aux_index));
      then new_exp;
      case Expression.CALL(call = Call.TYPED_REDUCTION()) algorithm
        new_exp := Expression.mapShallow(exp, function introduceSlicedStateAliasExp(set = set, map = map, iter = Iterator.expand(iter, exp.call), aux_index = aux_index));
      then new_exp;

      // just map deeper in search for der() calls
      else algorithm
        new_exp := Expression.mapShallow(exp, function introduceSlicedStateAliasExp(set = set, map = map, iter = iter, aux_index = aux_index));
      then new_exp;
    end match;
  end introduceSlicedStateAliasExp;

  annotation(__OpenModelica_Interface="nbackend");
end NBFunctionAlias;

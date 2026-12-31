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

encapsulated package NBAlias
"file:        NBAlias.mo
 package:     NBAlias
 description: This file contains the functions for the alias elimination module.
              It eliminates alias variables (ToDo: and resolves simple index reduction problems).
"

// ToDo:
// 1. simple state rules (with derivative replacement)
//    - state = state
//    - state = alg
//    - state = time
//    - state = const
// 2. write rateVar() and decide if we want an auxiliary for each set
//    - rateVar() --> mergeAttributes()
// 3. post causalize alias elimination
//    - for the ODE
//    - for jacobians/hessians (once we got hessians)
//    - for strong components in general
// 4. trivial solution a = b; a = -b; (or other cyclic sets)
//    - take an equation from the set, get both crefs in it (a,b)
//    - solve for a -> set a as known
//    - solve the rest of the set with causalize
//    - replacements a -> what it solves for in eq1 and apply on all eq in set
//    - find equation that solves b, and solve for b. add to replacements
//    - apply replacements on all eq

public
  import Module = NBModule;
protected
  // OF imports
  import DAE;

  // NF imports
  import BackendExtension = NFBackendExtension;
  import NFBackendExtension.{StateSelect, TearingSelect};
  import NFBackendExtension.{BackendInfo, VariableAttributes, VariableKind};
  import NFBinding.Binding;
  import Call = NFCall;
  import ComponentRef = NFComponentRef;
  import Expression = NFExpression;
  import ExpressionIterator = NFExpressionIterator;
  import Dimension = NFDimension;
  import Subscript = NFSubscript;
  import NFFunction.Function;
  import NFInstNode.InstNode;
  import Type = NFType;
  import Operator = NFOperator;
  import Variable = NFVariable;
  import NFPrefixes.Variability;

  // Backend imports
  import BackendDAE = NBackendDAE;
  import BEquation = NBEquation;
  import BVariable = NBVariable;
  import Causalize = NBCausalize;
  import DataReconciliation = NBDataReconciliation;
  import Differentiate = NBDifferentiate;
  import NBDifferentiate.{DifferentiationType, DifferentiationArguments};
  import NBEquation.{Equation, EquationAttributes, EquationKind, EquationPointers, EqData, Iterator, WhenEquationBody, WhenStatement};
  import Partition = NBPartition;
  import Replacements = NBReplacements;
  import SimplifyExp = NFSimplifyExp;
  import Solve = NBSolve;
  import NBSolve.Status;
  import StrongComponent = NBStrongComponent;
  import Tearing = NBTearing;
  import NBVariable.{VariablePointers, VariablePointer, VarData};
  import ASSC = NBASSC;

  // Util imports
  import Flags;
  import MetaModelica.Dangerous;
  import Slice = NBSlice;
  import StringUtil;
  import UnorderedMap;
  import UnorderedSet;
public

  // ==========================================================================
  //               Single Variable constants and functions
  // ==========================================================================
  constant Real NOMINAL_THRESHOLD = 1000.0;
  constant String ELEMENT_STR = "$ELEM" "name of the placeholders of array elements in alias sets";

  function pre
    "Wrapper function for any alias removal function. This will be
     called during simulation and gets the corresponding subfunction from
     Config."
    extends Module.wrapper;
    input Partition.Kind kind;
  protected
    Module.aliasPreInterface func = getPreModule();
  algorithm
    bdae := match bdae
      local
        VarData varData         "Data containing variable pointers";
        EqData eqData           "Data containing equation pointers";

      case BackendDAE.MAIN(varData = varData, eqData = eqData)
        algorithm
          (varData, eqData) := func(varData, eqData, kind);
          // allways apply clock alias
          (varData, eqData) := aliasClocks(varData, eqData, kind);
          bdae.varData := varData;
          bdae.eqData := eqData;
      then bdae;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end pre;

  function post
    extends Module.wrapper;
  protected
    Module.aliasPostInterface func = getPostModule();
  algorithm
    bdae := match bdae
      local
        VarData varData         "Data containing variable pointers";
        EqData eqData           "Data containing equation pointers";
        list<Partition.Partition> ode;

      case BackendDAE.MAIN(varData = varData, eqData = eqData)
        algorithm
          (ode, varData, eqData)  := List.mapFold2(bdae.ode, func, varData, eqData);
          bdae.ode                := ode;
          bdae.varData            := varData;
          bdae.eqData             := eqData;
      then bdae;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end post;

  function getPreModule
    "Returns the module function that was chosen by the user."
    output Module.aliasPreInterface func;
  protected
    String flag = "default"; //Flags.getConfigString(Flags.REMOVE_SIMPLE_EQUATIONS)
  algorithm
    func := match flag
      case "default" then aliasPreDefault;
      /* ... New alias modules have to be added here */
      else fail();
    end match;
  end getPreModule;

  function getPostModule
    "Returns the module function that was chosen by the user."
    output Module.aliasPostInterface func;
  protected
    String flag = "default"; //Flags.getConfigString(Flags.REMOVE_SIMPLE_EQUATIONS)
  algorithm
    func := match flag
      case "default" then aliasPostDefault;
      /* ... New alias modules have to be added here */
      else fail();
    end match;
  end getPostModule;

protected
  uniontype AliasSet "gets accumulated to find sets of alias equations and solve them"
    record PRE_SET
      list<ComponentRef> simple_variables         "list of all variables in this set";
      list<Pointer<Equation>> simple_equations    "list of all equations in this set";
      Option<Pointer<Equation>> const_opt         "optional constant binding of one variable";
    end PRE_SET;

    record POST_SET
      list<ComponentRef> simple_variables         "list of all variables in this set";
      Option<Pointer<Equation>> const_opt         "optional constant binding of one variable";
      Option<Pointer<Variable>> first_var;
    end POST_SET;

    function getSimpleVariables
      input AliasSet set;
      output list<ComponentRef> simple_variables;
    algorithm
      simple_variables := match set
        case PRE_SET() then set.simple_variables;
        case POST_SET() then set.simple_variables;
      end match;
    end getSimpleVariables;

    function setSimpleVariables
      input AliasSet set;
      input list<ComponentRef> simple_variables;
      output AliasSet newSet;
    algorithm
      newSet := match set
        case PRE_SET() then PRE_SET(simple_variables, set.simple_equations, set.const_opt);
        case POST_SET() then POST_SET(simple_variables, set.const_opt, set.first_var);
      end match;
    end setSimpleVariables;

    function getSimpleEquations
      input AliasSet set;
      output list<Pointer<Equation>> simple_equations;
    algorithm
      simple_equations := match set
        case PRE_SET() then set.simple_equations;
        else fail();
      end match;
    end getSimpleEquations;

    function setSimpleEquations
      input AliasSet set;
      input list<Pointer<Equation>> simple_equations;
      output AliasSet newSet;
    algorithm
      newSet := match set
        case PRE_SET() then PRE_SET(set.simple_variables, simple_equations, set.const_opt);
        else fail();
      end match;
    end setSimpleEquations;

    function getConstOpt
      input AliasSet set;
      output Option<Pointer<Equation>> const_opt;
    algorithm
      const_opt := match set
        case PRE_SET() then set.const_opt;
        case POST_SET() then set.const_opt;
      end match;
    end getConstOpt;

    function setConstOpt
      input AliasSet set;
      input Option<Pointer<Equation>> const_opt;
      output AliasSet newSet;
    algorithm
      newSet := match set
        case PRE_SET() then PRE_SET(set.simple_variables, set.simple_equations, const_opt);
        case POST_SET() then POST_SET(set.simple_variables, const_opt, set.first_var);
      end match;
    end setConstOpt;

    function toString
      input AliasSet set;
      output String str;
    protected
      Option<Pointer<Equation>> const_opt = getConstOpt(set);
      list<Pointer<Equation>> simple_equations = getSimpleEquations(set);
    algorithm
      if isSome(const_opt) then
        str := "\tConstant/Parameter/Input Binding: "
          + Equation.toString(Pointer.access(Util.getOption(const_opt))) + "\n";
      else
        str := "\t<No Constant/Parameter/Input Binding>\n";
      end if;
      if listEmpty(simple_equations) then
        str := str + "\t###<No Set Equations>\n";
      else
        str := str + "\t### Set Equations:\n";
        for eq in simple_equations loop
          str := str + Equation.toString(Pointer.access(eq), "\t") + "\n";
        end for;
      end if;
    end toString;
  end AliasSet;

  constant AliasSet EMPTY_PRE_SET = PRE_SET({}, {}, NONE());

  // needed for unordered map
  type SetPtr = Pointer<AliasSet>;

  uniontype CrefTpl "used for findCrefs()"
    record CREF_TPL
      Boolean cont                "false if search already resulted in non simple structure";
      Integer varCount            "variable count";
      Integer paramCount          "parameter/constant count";
      list<ComponentRef> cr_lst   "list of found variables for replacement";
    end CREF_TPL;
  end CrefTpl;

  constant CrefTpl EMPTY_CREF_TPL = CREF_TPL(true, 0, 0, {});
  constant CrefTpl FAILED_CREF_TPL = CREF_TPL(false, 0, 0, {});

  function aliasPreDefault
    "STEPS:
      1. collect alias sets (variables, equations, optional constant binding)
      2. balance sets - choose variable to keep if necessary
      3. match/sort set (linear w.r.t. unknowns since all equations contain two crefs at max and are simple/linear)
      4. apply replacements
      5. save replacements in bindings of alias variables
    "
    extends Module.aliasPreInterface;
  algorithm
    (varData, eqData) := match (varData, eqData)
      local
        String context;
        UnorderedMap<ComponentRef, Expression> replacements;
        EquationPointers newEquations;
        UnorderedSet<ComponentRef> alias_records;
        Pointer<list<Pointer<Equation>>> auxEquations = Pointer.create({});

      case (BVariable.VAR_DATA_SIM(), BEquation.EQ_DATA_SIM())
        algorithm
          context := "Simulation";
          // -----------------------------------
          //            1. 2. 3.
          // -----------------------------------
          alias_records := aliasRecords(eqData.simulation);
          (replacements, newEquations) := aliasCausalizePre(varData.unknowns, eqData.simulation, kind, eqData.uniqueIndex, context, alias_records);
          replacements := checkReplacements(replacements, exceptions(eqData.equations), eqData.uniqueIndex, function updateAuxEquationPre(auxEquations = auxEquations), kind);
          eqData.simulation := newEquations;
          // -----------------------------------
          //            4. 5.
          // -----------------------------------
          (eqData, varData) := aliasDefaultUpdateData(eqData, varData, context, replacements, Pointer.access(auxEquations), kind, SOME(alias_records));
      then (varData, eqData);

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end aliasPreDefault;

  function aliasPostDefault
    " collecting from sorted strong components.
    ToDo: do not causalize again. only call aliasDefaultUpdataData once and not for every partition.
    Note: Apply after causalization and inline after index reduction but before the initialization system is split off.
    STEPS:
      1. collect alias sets (variables, equations, optional constant binding)
      2. balance sets - choose variable to keep if necessary
      3. match/sort set (linear w.r.t. unknowns since all equations contain two crefs at max and are simple/linear)
      4. apply replacements
      5. save replacements in bindings of alias variables

    OR:
      for each comp:
        1. apply replacements to component equations
        2. if new equation is alias equation:
          2.1 add to replacements
          2.2 check if valid, else mark comp for removal
          2.3 merge LHS-cref into alias-set of RHS-cref or create new set
          2.4 rateVar to check if LHS-cref is 'better' than set varToKeep

      for each comp:
        3. replace again with final alias choices
        4. resolve occurrences that defy sorting (der(), pre(), delay(), ...)

      5. resolve attributes for all alias sets
    "
    extends Module.aliasPostInterface;
  protected
    array<StrongComponent> comps;
    array<Boolean> comps_to_remove = arrayCreate(arrayLength(comps), false);
    UnorderedMap<ComponentRef, Expression> replacements;
    UnorderedMap<ComponentRef, Integer> solved_map = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
    Pointer<list<Pointer<Equation>>> auxEquations = Pointer.create({});
  algorithm
    (varData, eqData) := match (partition.strongComponents, eqData)
      local
        list<Pointer<Variable>> alias_vars;
        list<Pointer<Equation>> alias_eqs = {};
        list<StrongComponent> new_comps = {};
        StrongComponent comp;
        ComponentRef cref;
        Pointer<Variable> var;
        Expression exp;
        UnorderedMap<ComponentRef, SetPtr> map = UnorderedMap.new<SetPtr>(ComponentRef.hash, ComponentRef.isEqual, arrayLength(comps));
        UnorderedSet<ComponentRef> alias_records;
        list<AliasSet> sets;
        Pointer<Pointer<Variable>> var_to_keep;
        UnorderedMap<ComponentRef, ExceptionKind> exceptionMap;

      case (SOME(comps), EqData.EQ_DATA_SIM()) algorithm
        // -----------------------------------
        //            1. 2. 3.
        // -----------------------------------
        /*(replacements, comps_to_remove, solved_map) := aliasCausalizePost(comps, Partition.Partition.getKind(partition), EqData.getUniqueIndex(eqData), aliasRecords(partition.equations));
        replacements := checkReplacements(replacements, exceptions(eqData), EqData.getUniqueIndex(eqData), function updateAuxEquationPost(comps = comps, comps_to_remove = comps_to_remove, solved_map = solved_map, auxEquations = auxEquations));

        // apply replacements on comps
        //comps := Replacements.applySimpleStrongComponents(comps, varData, replacements);

        // resolve comps to remove
        comps := removeStrongComponents(comps, comps_to_remove);

        // update local structures
        partition.equations := EquationPointers.addList(Pointer.access(auxEquations), partition.equations);
        partition.equations := EquationPointers.compress(partition.equations);
        alias_vars := list(BVariable.getVarPointer(cref, sourceInfo()) for cref in UnorderedMap.keyList(replacements));
        partition.unknowns  := VariablePointers.removeList(alias_vars, partition.unknowns);

        // -----------------------------------
        //            4. 5.
        // -----------------------------------
        (eqData, varData) := aliasDefaultUpdateData(eqData, varData, replacements, Pointer.access(auxEquations), Partition.Partition.getKind(partition), NONE());*/


        // empty replacements UnorderedMap new
        exceptionMap := exceptions(eqData.equations);
        replacements := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
        for i in 1:arrayLength(comps) loop
          comp := comps[i];
          comps[i] := match comp

            case comp as StrongComponent.SINGLE_COMPONENT()
              algorithm
                // 1. apply replacements on comp
                (comp, replacements) := Replacements.applySimpleStrongComponent(comp, replacements);
                //2. if new equation is alias equation
                // check isAlias / isSimple
                alias_records := aliasRecords(eqData.simulation); // or aliasRecords(partition.equations)
                if findSimpleComponent(comp, Pointer.access(eqData.uniqueIndex), map, solved_map, alias_records) then // delete = true
                  //2.1 add to replacements
                  UnorderedMap.add(BVariable.getVarName(comp.var), Util.getOption(Equation.getRHS(Pointer.access(comp.eqn))), replacements);
                  //2.2 check if valid
                  if isValidReplacement(BVariable.getVarName(comp.var), Util.getOption(Equation.getRHS(Pointer.access(comp.eqn))), exceptionMap) then
                    // replacement is valid -> mark comp for removal
                    comps_to_remove[i] := true;
                  end if;
                end if;
            then comp;
            else comp;
          end match;
        end for;

        // call resolveSetPost -> var_to_keep as output?
        sets := getSimpleSets(map);
        for set in sets loop
          (replacements, var_to_keep) := resolveSetPost(set, EqData.getUniqueIndex(eqData), replacements, Partition.Partition.getKind(partition));
        end for;

        // for each comp: 3. replace again with final alias choices 4. resolve occurrences that defy sorting (der(), pre(), delay(), ...)
        for i in 1:arrayLength(comps) loop
          comp := comps[i];
          _ := match comp

            case comp as StrongComponent.SINGLE_COMPONENT()
              algorithm
                // 1. check comps_to_remove: if true, then add to alias_eqs; if false, add to new_comps
                if comps_to_remove[i] then
                  alias_eqs := comp.eqn :: alias_eqs;
                else
                // 2. replace pre and implicit dependencies (ToDo: needs to be well defined)
                // 3. resolve replacements with new var_to_keep
                  (comp, replacements) := Replacements.applySimpleStrongComponent(comp, replacements);
                  new_comps := comp :: new_comps;
                end if;
            then comp;
            else algorithm
              (comp, replacements) := Replacements.applySimpleStrongComponent(comp, replacements);
              new_comps := comp :: new_comps;
            then comp;
          end match;
        end for;

        //5. resolve attributes for all alias sets
        // ToDo: split trivial / non-trivial
        partition.strongComponents := SOME(listArray(listReverse(new_comps)));
        eqData.removed := EquationPointers.addList(alias_eqs, eqData.removed);
        //(eqData, varData) := aliasDefaultUpdateData(eqData, varData, replacements, Pointer.access(auxEquations), Partition.Partition.getKind(partition), NONE());
      then (varData, eqData);
      else (varData, eqData);
    end match;
  end aliasPostDefault;

  function removeStrongComponents
    input output array<StrongComponent> comps;
    input array<Boolean> comps_to_remove;
  protected
    list<StrongComponent> new_comps = {};
  algorithm
    for i in 1:arrayLength(comps_to_remove) loop
      if comps_to_remove[i] then
        // if the comp needs to be removed, delete its equation
        () := match comps[i]
          local
            Pointer<Equation> eqn;
          case StrongComponent.SINGLE_COMPONENT(eqn = eqn) algorithm
            Pointer.update(eqn, Equation.DUMMY_EQUATION());
          then ();
          else ();
        end match;
      else
        // fill the new list if its not removed
        new_comps := comps[i] :: new_comps;
      end if;
    end for;
    // reverse list as we built it in reverse
    comps := listArray(listReverse(new_comps));
  end removeStrongComponents;

  function aliasDefaultUpdateData
    input output EqData eqData;
    input output VarData varData;
    input String context;
    input UnorderedMap<ComponentRef, Expression> replacements;
    input list<Pointer<Equation>> auxEquations;
    input Partition.Kind kind;
    input Option<UnorderedSet<ComponentRef>> alias_records "for the follow-up alias search, none after causalization";
  algorithm
    (varData, eqData) := match (varData, eqData)
      local
        UnorderedSet<VariablePointer> new_iters = UnorderedSet.new(BVariable.hash, BVariable.equalName);
        list<Pointer<Variable>> alias_vars, const_vars, non_trivial_alias;
        list<Pointer<Equation>> non_trivial_eqs, changed, start_eqs, aux_eqns = auxEquations;
        Pointer<list<Pointer<Variable>>> acc_discrete_states = Pointer.create({});
        Pointer<list<Pointer<Variable>>> acc_previous = Pointer.create({});

      case (BVariable.VAR_DATA_SIM(), BEquation.EQ_DATA_SIM()) algorithm
          // -----------------------------------
          // 4. apply replacements
          // 5. save replacements in bindings of alias variables
          // -----------------------------------
          changed := applyReplacements(eqData.equations, varData, replacements);
          // the auxiliary equations are not part of eqData yet
          _ := EquationPointers.mapExp(EquationPointers.fromList(aux_eqns), function Replacements.applySimpleExp(replacements = replacements),
            SOME(function Replacements.applySimpleCref(replacements = replacements)));
          // the follow-up removes equations, after causalization they belong to strong components
          if isSome(alias_records) then
            aux_eqns := aliasFollowUp(eqData.equations, varData, varData.unknowns, eqData.simulation, EqData.getUniqueIndex(eqData), context, replacements, changed, aux_eqns,
              Util.getOption(alias_records), kind, acc_discrete_states, acc_previous);
            simplifyEquations(aux_eqns, acc_discrete_states, acc_previous);
          end if;
          alias_vars := list(BVariable.getVarPointer(cref, sourceInfo()) for cref in UnorderedMap.keyList(replacements));

          // update record variability and flatten to record children
          for var in alias_vars loop
            BVariable.setRecordVariability(var, NFPrefixes.Variability.PARAMETER);
          end for;
          alias_vars := List.flatten(list(BVariable.getRecordChildrenOrSelf(var) for var in alias_vars));
          // nested records stay after flattening, their fields are replaced on their own
          alias_vars := list(var for var guard(not BVariable.isRecord(var)) in alias_vars);

          // save new equations and compress affected arrays(some might have been removed)
          eqData.simulation := EquationPointers.compress(eqData.simulation);
          // aliases between slices of arrays are kept as equations, use their start values anyway
          propagateSliceAliasStarts(eqData.simulation);
          eqData.equations  := EquationPointers.compress(eqData.equations);
          eqData.continuous := EquationPointers.compress(eqData.continuous);
          eqData.discretes  := EquationPointers.compress(eqData.discretes);
          eqData.initials   := EquationPointers.compress(eqData.initials);
          _ := BackendDAE.updateDiscreteStates(varData, acc_discrete_states, acc_previous);

          // remove alias vars from all relevant arrays
          varData.unknowns    := VariablePointers.removeList(alias_vars, varData.unknowns);
          varData.algebraics  := VariablePointers.removeList(alias_vars, varData.algebraics);
          varData.states      := VariablePointers.removeList(alias_vars, varData.states);
          varData.discretes   := VariablePointers.removeList(alias_vars, varData.discretes);
          varData.clocks      := VariablePointers.removeList(alias_vars, varData.clocks);
          varData.initials    := VariablePointers.removeList(alias_vars, varData.initials);

          // categorize alias vars and sort them to the correct arrays
          (non_trivial_alias, alias_vars) := List.splitOnTrue(alias_vars, BVariable.hasNonTrivialAliasBinding);

          // only remove trivial alias vars from the array of all variables
          varData.variables   := VariablePointers.removeList(alias_vars, varData.variables);

          // split off constant alias
          // update constant start values and add to parameters
          // otherwise they would not show in the result file
          (const_vars, alias_vars) := List.splitOnTrue(alias_vars, BVariable.hasConstOrParamAliasBinding);
          start_eqs := {};
          for var in const_vars loop
            // a record field can be in the list twice, the second time it already is a parameter
            if not BVariable.isParamOrConst(var) and BVariable.isFixed(var) and BVariable.hasUnfixedParameterBinding(var) then
              start_eqs := createStartEquation(var, eqData.uniqueIndex, start_eqs);
            end if;
            BVariable.setVarKind(var, VariableKind.PARAMETER(NONE()));
            BVariable.setBindingAsStart(var);
            // the binding defines the parameter, fixed = false of the variable no longer applies
            BVariable.setFixed(var, true, true);
          end for;
          varData.parameters := VariablePointers.addList(const_vars, varData.parameters);
          varData.knowns := VariablePointers.addList(const_vars, varData.knowns);

          // add only the actual 1/-1 alias vars to alias vars.
          varData.aliasVars := VariablePointers.addList(alias_vars, varData.aliasVars);
          varData.nonTrivialAlias := VariablePointers.addList(non_trivial_alias, varData.nonTrivialAlias);

          // add non trivial alias to removed
          non_trivial_eqs := list(Equation.generateBindingEquation(var, eqData.uniqueIndex, false, new_iters) for var in non_trivial_alias);
          eqData.removed := EquationPointers.addList(non_trivial_eqs, eqData.removed);
          eqData.equations := EquationPointers.addList(start_eqs, eqData.equations);
          eqData.initials := EquationPointers.addList(start_eqs, eqData.initials);
          // add all new iterators
      then (VarData.addTypedList(varData, UnorderedSet.toList(new_iters), NBVariable.VarData.VarType.ITERATOR), EqData.addUntypedList(eqData, aux_eqns, false));

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end aliasDefaultUpdateData;

  function createStartEquation
    "The initial equation v = v.start of a variable that is no longer an unknown."
    input Pointer<Variable> var;
    input Pointer<Integer> idx;
    input output list<Pointer<Equation>> eqs;
  protected
    Expression lhs = Expression.fromCref(BVariable.getVarName(var)), rhs;
    EquationKind kind;
    Type ty = Expression.typeOf(lhs);
  algorithm
    () := match BVariable.getStartAttribute(var)
      case SOME(rhs)
        algorithm
          if Type.isArray(ty) and not Type.isArray(Expression.typeOf(rhs)) then
            rhs := Expression.fillType(ty, rhs);
          end if;
          kind := if BVariable.isContinuous(var, true) then EquationKind.CONTINUOUS else EquationKind.DISCRETE;
          eqs := Equation.makeAssignment(lhs, rhs, idx, NBEquation.START_STR, Iterator.EMPTY(),
            EquationAttributes.default(kind, true)) :: eqs;
        then ();

      else ();
    end match;
  end createStartEquation;

  type ElementStarts = UnorderedMap<Integer, Expression> "start values of array elements by flat index";
  type SymbolicStarts = list<tuple<list<Expression>, Expression>> "start values of array elements by parameter subscripts (e.g. x[n] of a resizable array)";

  function propagateSliceAliasStarts
    "Alias for-equations between slices of arrays (e.g. a[i].x = b[i].y[1]) can not be
    removed, since only full arrays are replaced. Like for removed aliases, a variable without
    start value gets the literal start values of its alias elements, the other elements keep
    the default start value zero."
    input EquationPointers equations;
  protected
    UnorderedMap<ComponentRef, UnorderedMap<Integer, Expression>> starts;
    UnorderedMap<ComponentRef, SymbolicStarts> sym_starts;
    Pointer<Variable> var_ptr;
    Variable var;
    Type ty;
    list<Integer> sizes;
    array<Expression> elements;
    SymbolicStarts entries;
  algorithm
    starts := UnorderedMap.new<ElementStarts>(ComponentRef.hash, ComponentRef.isEqual);
    sym_starts := UnorderedMap.new<SymbolicStarts>(ComponentRef.hash, ComponentRef.isEqual);
    EquationPointers.map(equations, function collectSliceAliasStarts(starts = starts, sym_starts = sym_starts));
    // variables with elements at parameter subscripts get a conditional array constructor
    for tpl in UnorderedMap.toList(sym_starts) loop
      var_ptr := BVariable.getVarPointer(Util.tuple21(tpl), sourceInfo());
      var := Pointer.access(var_ptr);
      ty := Variable.typeOf(var);
      entries := Util.tuple22(tpl);
      if UnorderedMap.contains(Util.tuple21(tpl), starts) then
        sizes := list(Dimension.size(dim) for dim in Type.arrayDims(ty));
        for elem in UnorderedMap.toList(UnorderedMap.getSafe(Util.tuple21(tpl), starts, sourceInfo())) loop
          entries := (list(Expression.INTEGER(l + 1) for l in listReverse(Slice.indexToLocation(Util.tuple21(elem), sizes))), Util.tuple22(elem)) :: entries;
        end for;
        UnorderedMap.remove(Util.tuple21(tpl), starts);
      end if;
      Pointer.update(var_ptr, BVariable.setStartAttribute(var, conditionalStart(entries, Type.arrayDims(ty), Type.arrayElementType(ty)), true));
      if Flags.isSet(Flags.DUMP_REPL) then
        print("[propagateSliceAliasStarts] start of " + ComponentRef.toString(Util.tuple21(tpl)) + ": "
          + Expression.toString(Util.getOption(BVariable.getStartAttribute(var_ptr))) + "\n");
      end if;
    end for;
    for tpl in UnorderedMap.toList(starts) loop
      var_ptr := BVariable.getVarPointer(Util.tuple21(tpl), sourceInfo());
      var := Pointer.access(var_ptr);
      ty := Variable.typeOf(var);
      sizes := list(Dimension.size(dim) for dim in Type.arrayDims(ty));
      elements := arrayCreate(List.fold(sizes, intMul, 1), Expression.makeZero(Type.arrayElementType(ty)));
      for elem in UnorderedMap.toList(Util.tuple22(tpl)) loop
        arrayUpdate(elements, Util.tuple21(elem) + 1, Util.tuple22(elem));
      end for;
      Pointer.update(var_ptr, BVariable.setStartAttribute(var, reshapeStart(elements, sizes, Type.arrayElementType(ty), 0), true));
      if Flags.isSet(Flags.DUMP_REPL) then
        print("[propagateSliceAliasStarts] start of " + ComponentRef.toString(Util.tuple21(tpl)) + ": "
          + Expression.toString(Util.getOption(BVariable.getStartAttribute(var_ptr))) + "\n");
      end if;
    end for;
  end propagateSliceAliasStarts;

  function conditionalStart
    "{if i1 == s1 and ... then v elseif ... else 0 for ...} of the elements (subscripts, value),
    the first entry for an element is taken"
    input SymbolicStarts entries;
    input list<Dimension> dims;
    input Type elemTy;
    output Expression exp = Expression.makeZero(elemTy);
  protected
    list<InstNode> nodes = list(InstNode.newUniqueIterator(sourceInfo()) for d in dims);
    list<Expression> iter_exps = list(Expression.CREF(Type.INTEGER(), ComponentRef.makeIterator(n, Type.INTEGER())) for n in nodes);
    list<tuple<InstNode, Expression>> iters = {};
    Expression cond;
    list<Expression> conds;
  algorithm
    for entry in listReverse(entries) loop
      conds := list(Expression.RELATION(i, Operator.makeEqual(Type.INTEGER()), sub, -1) threaded for i in iter_exps, sub in Util.tuple21(entry));
      cond :: conds := conds;
      for c in conds loop
        cond := Expression.LBINARY(cond, Operator.makeAnd(Type.BOOLEAN()), c);
      end for;
      exp := Expression.IF(elemTy, cond, Util.tuple22(entry), exp);
    end for;
    // like makeBoundCall: the iterators in reverse order of the dimensions
    for tpl in List.zip(nodes, dims) loop
      iters := (Util.tuple21(tpl), Expression.RANGE(Type.ARRAY(Type.INTEGER(), {Util.tuple22(tpl)}), Expression.INTEGER(1), NONE(), Dimension.sizeExp(Util.tuple22(tpl)))) :: iters;
    end for;
    exp := Expression.CALL(Call.TYPED_ARRAY_CONSTRUCTOR(Type.liftArrayLeftList(elemTy, dims),
      Variability.PARAMETER, NFPrefixes.Purity.PURE, exp, iters));
  end conditionalStart;

  function parameterSubscripts
    "the subscripts of an element cref if they are all parameter expressions, one per dimension"
    input Expression elem;
    input Type ty "type of the variable";
    output Option<list<Expression>> subs = NONE();
  protected
    list<Expression> exps;
  algorithm
    () := match elem
      case Expression.CREF() algorithm
        exps := list(Subscript.toExp(sub) for sub in ComponentRef.subscriptsAllFlat(elem.cref));
        if listLength(exps) == Type.dimensionCount(ty) and List.all(list(Subscript.isIndex(sub) for sub in ComponentRef.subscriptsAllFlat(elem.cref)), Util.id)
           and List.all(exps, isParameterExpression) then
          subs := SOME(exps);
        end if;
      then ();
      else ();
    end match;
  end parameterSubscripts;

  function startTargetSource
    "For an alias of two real variables where exactly one has a start value:
    target is the one without, source the one with the start value."
    input ComponentRef cref1;
    input ComponentRef cref2;
    output ComponentRef target = cref1;
    output ComponentRef source = cref2;
    output Boolean valid = false;
  protected
    Pointer<Variable> var1 = BVariable.getVarPointer(cref1, sourceInfo());
    Pointer<Variable> var2 = BVariable.getVarPointer(cref2, sourceInfo());
  algorithm
    if BVariable.isParamOrConst(var1) or BVariable.isParamOrConst(var2)
      or not Type.isReal(Type.arrayElementType(Variable.typeOf(Pointer.access(var1))))
      or not Type.isReal(Type.arrayElementType(Variable.typeOf(Pointer.access(var2)))) then
      return;
    end if;
    (target, source, valid) := match (BVariable.getStartAttribute(var1), BVariable.getStartAttribute(var2))
      case (NONE(), SOME(_)) then (cref1, cref2, true);
      case (SOME(_), NONE()) then (cref2, cref1, true);
      else (cref1, cref2, false);
    end match;
  end startTargetSource;

  function collectSliceAliasStarts
    input output Equation eqn;
    input UnorderedMap<ComponentRef, UnorderedMap<Integer, Expression>> starts;
    input UnorderedMap<ComponentRef, SymbolicStarts> sym_starts;
  protected
    constant Integer max_size = 100000;
    ComponentRef cref1, cref2, target, source;
    Boolean valid;
    list<ComponentRef> names;
    list<Expression> ranges;
    list<Option<Iterator>> maps;
    list<list<Integer>> values = {{}};
    Integer start, step, stop;
    UnorderedMap<ComponentRef, Expression> repl;
    UnorderedMap<Integer, Expression> elem_starts;
    Expression start_exp, elem_exp;
    Option<Integer> index;
    list<tuple<Integer, Expression>> elems = {};
    SymbolicStarts sym_elems = {};
    Option<list<Expression>> sym_subs;
    Expression target_elem;
    Type target_ty, source_ty;
  algorithm
    () := match eqn
      case Equation.FOR_EQUATION(body = {Equation.SCALAR_EQUATION(lhs = Expression.CREF(cref = cref1), rhs = Expression.CREF(cref = cref2))}) algorithm
        (target, source, valid) := startTargetSource(cref1, cref2);
        if not valid then
          return;
        end if;
        SOME(start_exp) := BVariable.getStartAttribute(BVariable.getVarPointer(source, sourceInfo()));
        source_ty := Variable.typeOf(Pointer.access(BVariable.getVarPointer(source, sourceInfo())));

        // all combinations of the iterator values (only literal ranges)
        (names, ranges, maps) := Iterator.getFrames(eqn.iter);
        for tpl in List.zip3(names, ranges, maps) loop
          () := match tpl
            case (_, Expression.RANGE(), NONE()) guard(Expression.isLiteral(Util.tuple32(tpl))) algorithm
              (start, step, stop) := Expression.getIntegerRange(Util.tuple32(tpl), false);
              values := List.flatten(list(list(v :: vs for v in List.intRange3(start, step, stop)) for vs in values));
            then ();
            else algorithm return; then ();
          end match;
        end for;
        if listLength(values) > max_size then return; end if;

        for vs in values loop
          repl := UnorderedMap.fromLists(names, list(Expression.INTEGER(v) for v in listReverse(vs)), ComponentRef.hash, ComponentRef.isEqual);
          // start value of the source element
          elem_exp := SimplifyExp.simplify(Expression.map(Expression.fromCref(source), function Replacements.applySimpleExp(replacements = repl)));
          elem_exp := match elem_exp
            case Expression.CREF() then BVariable.startElement(ComponentRef.subscriptsAllFlat(elem_exp.cref), start_exp, source_ty);
            else Expression.EMPTY(Type.UNKNOWN());
          end match;
          if not Expression.isLiteral(elem_exp) then return; end if;
          // flat index of the target element, or its parameter subscripts (e.g. x[n] of a resizable array)
          target_elem := SimplifyExp.simplify(Expression.map(Expression.fromCref(target), function Replacements.applySimpleExp(replacements = repl)));
          index := match target_elem
            case Expression.CREF() then BVariable.flatIndex(target_elem.cref);
            else NONE();
          end match;
          if isSome(index) then
            elems := (Util.getOption(index), elem_exp) :: elems;
          else
            sym_subs := parameterSubscripts(target_elem, Variable.typeOf(Pointer.access(BVariable.getVarPointer(target, sourceInfo()))));
            if isNone(sym_subs) then return; end if;
            sym_elems := (Util.getOption(sym_subs), elem_exp) :: sym_elems;
          end if;
        end for;

        target := ComponentRef.stripSubscriptsAll(target);
        if not listEmpty(elems) then
          elem_starts := UnorderedMap.getOrDefault(target, starts, UnorderedMap.new<Expression>(Util.id, intEq));
          for elem in elems loop
            UnorderedMap.add(Util.tuple21(elem), Util.tuple22(elem), elem_starts);
          end for;
          UnorderedMap.add(target, elem_starts, starts);
        end if;
        if not listEmpty(sym_elems) then
          UnorderedMap.add(target, listAppend(UnorderedMap.getOrDefault(target, sym_starts, {}), listReverse(sym_elems)), sym_starts);
        end if;
      then ();

      // an element of an array aliased to a scalar, e.g. a.h[1] = h_liq
      case Equation.SCALAR_EQUATION(lhs = Expression.CREF(cref = cref1), rhs = Expression.CREF(cref = cref2)) algorithm
        (target, source, valid) := startTargetSource(cref1, cref2);
        if not valid then
          return;
        end if;
        // only elements of arrays, scalar aliases are removed
        if not Type.isArray(Variable.typeOf(Pointer.access(BVariable.getVarPointer(target, sourceInfo())))) then
          return;
        end if;
        SOME(start_exp) := BVariable.getStartAttribute(BVariable.getVarPointer(source, sourceInfo()));
        elem_exp := BVariable.startElement(ComponentRef.subscriptsAllFlat(source), start_exp, Variable.typeOf(Pointer.access(BVariable.getVarPointer(source, sourceInfo()))));
        if Expression.isEmpty(elem_exp) or not (Expression.isLiteral(elem_exp) or isParameterExpression(elem_exp)) then return; end if;
        index := BVariable.flatIndex(target);
        if isSome(index) then
          target := ComponentRef.stripSubscriptsAll(target);
          elem_starts := UnorderedMap.getOrDefault(target, starts, UnorderedMap.new<Expression>(Util.id, intEq));
          UnorderedMap.add(Util.getOption(index), elem_exp, elem_starts);
          UnorderedMap.add(target, elem_starts, starts);
        else
          // an element at parameter subscripts (e.g. x[n] of a resizable array)
          sym_subs := parameterSubscripts(Expression.fromCref(target), Variable.typeOf(Pointer.access(BVariable.getVarPointer(target, sourceInfo()))));
          if isNone(sym_subs) then return; end if;
          target := ComponentRef.stripSubscriptsAll(target);
          UnorderedMap.add(target, listAppend(UnorderedMap.getOrDefault(target, sym_starts, {}), {(Util.getOption(sym_subs), elem_exp)}), sym_starts);
        end if;
      then ();

      else ();
    end match;
  end collectSliceAliasStarts;

  function isParameterExpression
    "true if the scalar expression only depends on parameters and constants"
    input Expression exp;
    output Boolean b = not Type.isArray(Expression.typeOf(exp))
      and not Expression.contains(exp, isNonParameterCref);
  end isParameterExpression;

  function isNonParameterCref
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then ComponentRef.isTime(exp.cref)
        or not BVariable.checkCref(exp.cref, BVariable.isParamOrConst, sourceInfo());
      else false;
    end match;
  end isNonParameterCref;

  function reshapeStart
    "nested array of the flat elements for the dimension sizes"
    input array<Expression> elements;
    input list<Integer> sizes;
    input Type elemTy;
    input Integer offset;
    output Expression exp;
  protected
    Integer n, stride;
    list<Integer> rest;
  algorithm
    exp := match sizes
      case {} then elements[offset + 1];
      case n :: rest algorithm
        stride := List.fold(rest, intMul, 1);
      then Expression.makeArrayCheckLiteral(Type.liftArrayLeftList(elemTy, list(Dimension.fromInteger(s) for s in sizes)),
        listArray(list(reshapeStart(elements, rest, elemTy, offset + (i - 1) * stride) for i in 1:n)));
    end match;
  end reshapeStart;

  function exceptions
    input EquationPointers equations;
    output UnorderedMap<ComponentRef, ExceptionKind> exceptionMap = UnorderedMap.new<ExceptionKind>(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    EquationPointers.map(equations, function filterExceptionsEquation(acc = exceptionMap));
  end exceptions;

  function checkReplacements
    "Checks validity of all replacements, returns all valid replacements and auxiliary equations"
    input UnorderedMap<ComponentRef, Expression> replacements;
    input UnorderedMap<ComponentRef, ExceptionKind> exceptionMap;
    input Pointer<Integer> uniqueIndex;
    input updateAuxEquation updateFunc;
    input Partition.Kind kind;
    input Boolean dump = true;
    output UnorderedMap<ComponentRef, Expression> newReplacements = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    ComponentRef cref;
    Pointer<Variable> var;
    Expression exp;
    Pointer<Equation> aux_eqn;
    EquationAttributes attr;
    list<Pointer<Equation>> dump_eqns = {};
    String kindStr = Partition.Partition.kindToString(kind);
  algorithm
    for keyValueTpl in UnorderedMap.toList(replacements) loop
      (cref, exp) := keyValueTpl;
      var := BVariable.getVarPointer(cref, sourceInfo());
      if isValidReplacement(cref, exp, exceptionMap) then
        // replacement is valid - add to newReplacements
        UnorderedMap.add(cref, exp, newReplacements);
      else
        // add auxiliary equation as the cref cannot be replaced
        attr      := BackendDAE.lowerEquationAttributes(ComponentRef.getSubscriptedType(cref), false);
        aux_eqn   := Equation.makeAssignment(Expression.fromCref(cref), exp, uniqueIndex, kindStr, Iterator.EMPTY(), attr);
        dump_eqns := aux_eqn :: dump_eqns;
        updateFunc(aux_eqn, cref);
      end if;
    end for;

    if dump and Flags.isSet(Flags.DUMP_REPL) then
      dumpReplacements(newReplacements, dump_eqns);
    end if;
  end checkReplacements;

  partial function updateAuxEquation
    input Pointer<Equation> aux_eqn;
    input ComponentRef solved_cref;
  end updateAuxEquation;

  function updateAuxEquationPre extends updateAuxEquation;
    input Pointer<list<Pointer<Equation>>> auxEquations;
  algorithm
    Pointer.update(auxEquations, aux_eqn :: Pointer.access(auxEquations));
  end updateAuxEquationPre;

  function updateAuxEquationPost extends updateAuxEquation;
    input array<StrongComponent> comps;
    input array<Boolean> comps_to_remove;
    input UnorderedMap<ComponentRef, Integer> solved_map;
    input Pointer<list<Pointer<Equation>>> auxEquations;
  protected
    Integer index = UnorderedMap.getSafe(solved_cref, solved_map, sourceInfo());
  algorithm
    Pointer.update(auxEquations, aux_eqn :: Pointer.access(auxEquations));
    () := match comps[index]
      local
        StrongComponent comp;

      // replace the component's equation
      case comp as StrongComponent.SINGLE_COMPONENT() algorithm
        comp.eqn := aux_eqn;
        arrayUpdate(comps, index, comp);
        arrayUpdate(comps_to_remove, index, false);
      then ();

      // cannot replace -> throw error
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed. Supposed to update equation but can't for component:\n"
          + StrongComponent.toString(comps[index])});
      then fail();
    end match;
  end updateAuxEquationPost;

  function removeEquation
    input Pointer<Equation> eqn;
    input UnorderedSet<ComponentRef> eqns_to_remove;
    output Boolean delete = UnorderedSet.contains(Equation.getEqnName(eqn), eqns_to_remove);
  end removeEquation;

  function isValidReplacement
    "Checks if a replacement (cref, exp) is valid"
    input ComponentRef cref;
    input Expression exp;
    input UnorderedMap<ComponentRef, ExceptionKind> exceptionMap;
    output Boolean b = true;
  algorithm
    b := match (UnorderedMap.get(cref, exceptionMap), exp)
      // array elements keep their equations
      case (_, _) guard(isElementReplacement((cref, exp))) then false;
      // no exception for this cref
      case (NONE(), _) then true;
      // cref exception. only allow replacement by a cref
      case (SOME(ExceptionKind.CREF_ALIAS), Expression.CREF()) then true;
      // disallow other exceptions
      else false;
    end match;
  end isValidReplacement;

  // different kinds of exceptions
  type ExceptionKind = enumeration(NO_ALIAS, CREF_ALIAS);

  function filterExceptionsEquation
    input output Equation eqn;
    input UnorderedMap<ComponentRef, ExceptionKind> acc;
  algorithm
    () := match eqn
      // algorithm outputs shall not be replaced
      case Equation.ALGORITHM() algorithm
        for cref in eqn.alg.outputs loop
          UnorderedMap.add(cref, ExceptionKind.NO_ALIAS, acc);
        end for;
      then ();
      // when-equation left hand sides can only be replaced by crefs
      case Equation.WHEN_EQUATION() algorithm
        filterExceptionsWhenBody(eqn.body, acc);
      then ();
      case Equation.FOR_EQUATION() algorithm
        for body_eqn in eqn.body loop
          () := match body_eqn
            case Equation.WHEN_EQUATION() algorithm
              filterExceptionsWhenBody(body_eqn.body, acc);
            then ();
            else ();
          end match;
        end for;
      then ();
      else ();
    end match;
    Equation.map(eqn, function filterExceptions(acc = acc));
  end filterExceptionsEquation;

  function filterExceptionsWhenBody
    input WhenEquationBody body;
    input UnorderedMap<ComponentRef, ExceptionKind> acc;
  protected
    ComponentRef cref;
  algorithm
    for stmt in body.when_stmts loop
      () := match stmt
        case WhenStatement.ASSIGN(lhs = Expression.CREF(cref = cref)) algorithm
          UnorderedMap.tryAdd(cref, ExceptionKind.CREF_ALIAS, acc);
        then ();
        case WhenStatement.REINIT() algorithm
          UnorderedMap.tryAdd(ComponentRef.stripSubscriptsAll(stmt.stateVar), ExceptionKind.CREF_ALIAS, acc);
        then ();
        else ();
      end match;
    end for;
    if isSome(body.else_when) then
      filterExceptionsWhenBody(Util.getOption(body.else_when), acc);
    end if;
  end filterExceptionsWhenBody;

  function filterExceptions
    "Filter expression for all forbidden aliases (pre, dynamic optimization annotations, ...)"
    input output Expression exp;
    input UnorderedMap<ComponentRef, ExceptionKind> acc;
  algorithm
    () := match exp
      local
        Call call;
        ComponentRef cref;

      // [PRE] all variables in pre() call shall not be replaced
      case Expression.CALL(call = call as Call.TYPED_CALL(arguments = {Expression.CREF(cref = cref)}))
      guard(AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn)) == "pre") algorithm
        UnorderedMap.add(cref, ExceptionKind.NO_ALIAS, acc);
      then ();

      // [POST] the same goes for pre() and previous() variables after causalization
      case Expression.CREF() guard(BVariable.isPrevious(BVariable.getVarPointer(exp.cref, sourceInfo()))) algorithm
        UnorderedMap.add(exp.cref, ExceptionKind.NO_ALIAS, acc);
      then ();

      // [POST] the same goes for discrete states after causalization
      case Expression.CREF() guard(BVariable.isDiscreteState(BVariable.getVarPointer(exp.cref, sourceInfo()))) algorithm
        UnorderedMap.add(exp.cref, ExceptionKind.NO_ALIAS, acc);
      then ();

      // [POST] cannot replace state derivatives
      case Expression.CREF() guard(BVariable.isStateDerivative(BVariable.getVarPointer(exp.cref, sourceInfo()))) algorithm
        UnorderedMap.add(exp.cref, ExceptionKind.NO_ALIAS, acc);
      then ();

      // [ALL] cannot replace toplevel inputs
      case Expression.CREF() guard(Variable.isTopLevelInput(BVariable.getVar(exp.cref, sourceInfo()))) algorithm
        UnorderedMap.add(exp.cref, ExceptionKind.NO_ALIAS, acc);
      then ();

      // previous(x) is the start value of x at the first tick
      case Expression.CALL(call = call as Call.TYPED_CALL(arguments = {Expression.CREF(cref = cref)}))
      guard(AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn)) == "previous") algorithm
        UnorderedMap.add(ComponentRef.stripSubscriptsAll(cref), ExceptionKind.NO_ALIAS, acc);
      then ();

      case Expression.CREF() algorithm
        // TODO: add guard here (dont do alias for optimization annotations)
        // UnorderedSet.add(cref, acc);
      then ();

      // tuple elements shall not be replaced by something that is not a cref
      case Expression.TUPLE() algorithm
        for elem in exp.elements loop
          () := match elem
            case Expression.CREF() algorithm
              UnorderedMap.add(elem.cref, ExceptionKind.CREF_ALIAS, acc);
            then ();
            else ();
          end match;
        end for;
      then ();

      else ();
    end match;
  end filterExceptions;

  function dumpReplacements
    input UnorderedMap<ComponentRef, Expression> replacements;
    input list<Pointer<Equation>> auxEquations = {};
  algorithm
    print(Replacements.simpleToString(replacements) + "\n");
    if not listEmpty(auxEquations) then
      print(StringUtil.headline_4("[dumprepl] Found But Illegal Alias Replacements (added as equations):"));
      for eqPtr in auxEquations loop
        print("\t" + Equation.toString(Pointer.access(eqPtr)) + "\n");
      end for;
      print("\n");
    end if;
  end dumpReplacements;

  function aliasClocks
    "STEPS:
      1. collect alias sets (variables, equations, optional constant binding)
      2. balance sets - choose variable to keep if necessary
      3. match/sort set (linear w.r.t. unknowns since all equations contain two crefs at max and are simple/linear)
      4. apply replacements
      5. save replacements in bindings of alias variables
    "
      extends Module.aliasPreInterface;
  algorithm
    (varData, eqData) := match (varData, eqData)
      local
        UnorderedMap<ComponentRef, Expression> replacements;
        EquationPointers newEquations;
        list<Pointer<Variable>> alias_vars;
        list<Pointer<Equation>> changed;
        Pointer<list<Pointer<Equation>>> auxEquations = Pointer.create({});
        Pointer<list<Pointer<Variable>>> acc_discrete_states = Pointer.create({});
        Pointer<list<Pointer<Variable>>> acc_previous = Pointer.create({});

      case (BVariable.VAR_DATA_SIM(), BEquation.EQ_DATA_SIM())
        algorithm
          // -----------------------------------
          //            1. 2. 3.
          // -----------------------------------
          (replacements, newEquations) := aliasCausalizePre(varData.clocks, eqData.clocked, kind, eqData.uniqueIndex, "Clocked", aliasRecords(eqData.clocked));
          replacements := checkReplacements(replacements, exceptions(eqData.clocked), eqData.uniqueIndex, function updateAuxEquationPre(auxEquations = auxEquations), kind);

          // -----------------------------------
          // 4. apply replacements
          // 5. save replacements in bindings of alias variables
          // -----------------------------------
          changed := applyReplacements(eqData.equations, varData, replacements);
          simplifyEquations(listAppend(filterEquations(changed, eqData.equations), Pointer.access(auxEquations)), acc_discrete_states, acc_previous);
          alias_vars := list(BVariable.getVarPointer(cref, sourceInfo()) for cref in UnorderedMap.keyList(replacements));

          // the clocked equations are not part of eqData.equations
          _ := EquationPointers.mapExp(newEquations, function Replacements.applySimpleExp(replacements = replacements),
            SOME(function Replacements.applySimpleCref(replacements = replacements)));

          // save new equations and compress affected arrays(some might have been removed)
          eqData.clocked    := EquationPointers.compress(newEquations);
          eqData.initials   := EquationPointers.compress(eqData.initials);
          _ := BackendDAE.updateDiscreteStates(varData, acc_discrete_states, acc_previous);

          // remove alias variables from clocks and add to alias
          varData.clocks    := VariablePointers.removeList(alias_vars, varData.clocks);
          varData.aliasVars := VariablePointers.addList(alias_vars, varData.aliasVars);
      then (varData, EqData.addUntypedList(eqData, Pointer.access(auxEquations), false));

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end aliasClocks;

  function aliasCausalizePre
    "STEPS:
      1. collect alias sets (variables, equations, optional constant binding)
      2. balance sets - choose variable to keep if necessary
      3. match/sort set (linear w.r.t. since all equations contain two unknown crefs at max and are simple/linear)
    "
    input VariablePointers variables;
    input EquationPointers equations;
    input Partition.Kind kind;
    input Pointer<Integer> index;
    input String context;
    input UnorderedSet<ComponentRef> alias_records "records of simple record equations";
    input Boolean dumpEmpty = true;
    output UnorderedMap<ComponentRef, Expression> replacements;
    output EquationPointers newEquations = equations;
  protected
    UnorderedMap<ComponentRef, SetPtr> map = UnorderedMap.new<SetPtr>(ComponentRef.hash, ComponentRef.isEqual, VariablePointers.size(variables));
  algorithm
    // ------------------------------------------------------------------------------
    // 1. collect alias sets (variables, equations, optional constant binding)
    // ------------------------------------------------------------------------------
    // collect (cref) -> (simpleSet) map, the equations are removed once the sets are complete
    for eq_ptr in EquationPointers.toList(equations) loop
      (map, _) := findSimpleEquation(eq_ptr, map, false, alias_records);
    end for;
    replacements := aliasReplacements(map, kind, index, context, dumpEmpty, SOME(equations));
  end aliasCausalizePre;

  function aliasCausalizePost
    "alias module after causalization"
    input array<StrongComponent> comps;
    input Partition.Kind kind;
    input Pointer<Integer> index;
    input UnorderedSet<ComponentRef> alias_records "records of simple record equations";
    output UnorderedMap<ComponentRef, Expression> replacements;
    output array<Boolean> comps_to_remove = arrayCreate(arrayLength(comps), false);
    output UnorderedMap<ComponentRef, Integer> solved_map = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    UnorderedMap<ComponentRef, SetPtr> map = UnorderedMap.new<SetPtr>(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    // ------------------------------------------------------------------------------
    // 1. collect alias sets (variables, equations, optional constant binding)
    // ------------------------------------------------------------------------------
    // collect (cref) -> (simpleSet) map
    for i in 1:arrayLength(comps) loop
      comps_to_remove[i] := findSimpleComponent(comps[i], i, map, solved_map, alias_records);
    end for;
    replacements  := aliasReplacements(map, kind, index, "Post Causalization");
  end aliasCausalizePost;

  function aliasReplacements
    input UnorderedMap<ComponentRef, SetPtr> map;
    input Partition.Kind kind;
    input Pointer<Integer> index;
    input String context;
    input Boolean dumpEmpty = true;
    input Option<EquationPointers> equations = NONE() "before causalization: the replaced equations of the sets are removed";
    output UnorderedMap<ComponentRef, Expression> replacements;
  protected
    Integer setIdx = 1;
    list<AliasSet> sets;
    UnorderedMap<ComponentRef, Expression> set_repl;
    list<Pointer<Equation>> kept;
  algorithm
    sets := getSimpleSets(map);
    if isSome(equations) then
      // sets of array elements keep their equations
      sets := list(set for set guard(not List.all(AliasSet.getSimpleVariables(set), ComponentRef.hasSubscripts)) in sets);
    end if;
    if Flags.isSet(Flags.DUMP_REPL) and (dumpEmpty or not listEmpty(sets)) then
      print(StringUtil.headline_2("[dumprepl] " + context + " Alias Sets:") + "\n");
      if listEmpty(sets) then
        print("<No " + context + " Alias Sets>\n\n");
      else
        for set in sets loop
          print(StringUtil.headline_4("Alias Set " + intString(setIdx) + ":") + AliasSet.toString(set) + "\n");
          setIdx := setIdx + 1;
        end for;
      end if;
    end if;

    // --------------------------------------------------------------------------------------------------------
    // 2. balance sets - choose variable to keep if necessary
    // 3. match/sort set (linear w.r.t. vars since all equations contain two crefs at max and are simple/linear)
    // --------------------------------------------------------------------------------------------------------
    replacements := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    for set in sets loop
      if isNone(equations) then
        replacements := createReplacementRules(set, index, replacements, kind);
      elseif not List.any(AliasSet.getSimpleVariables(set), ComponentRef.hasSubscripts) then
        replacements := createReplacementRules(set, index, replacements, kind);
        removeSetEquations(set, {}, Util.getOption(equations));
      else
        set_repl := createElementReplacementRules(set, index, UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual), kind);
        // the set keeps its equations if every replacement involves array elements
        if not List.all(UnorderedMap.toList(set_repl), isElementReplacement) then
          kept := keepElementEquations(set, set_repl);
          for tpl in UnorderedMap.toList(set_repl) loop
            UnorderedMap.add(Util.tuple21(tpl), Util.tuple22(tpl), replacements);
          end for;
          removeSetEquations(set, kept, Util.getOption(equations));
        end if;
      end if;
    end for;
  end aliasReplacements;

  function findSimpleComponent
    input StrongComponent comp;
    input Integer index;
    input UnorderedMap<ComponentRef, SetPtr> map;
    input UnorderedMap<ComponentRef, Integer> solved_map;
    input UnorderedSet<ComponentRef> alias_records;
    output Boolean delete;
  algorithm
    delete := match comp
      case StrongComponent.SINGLE_COMPONENT() algorithm
        (_, delete) := findSimpleEquation(comp.eqn, map, true, alias_records = alias_records);
        if delete then
          UnorderedMap.add(BVariable.getVarName(comp.var), index, solved_map);
        end if;
      then delete;
      else false;
    end match;
  end findSimpleComponent;

  function createElementReplacementRules
    "Creates replacement rules for a set with array elements, e.g. a[1] = b. The elements are
    replaced by scalar placeholders for createReplacementRules. Elements do not replace and are
    not replaced (see isValidReplacement), so they keep their attributes. A kept scalar can get
    the start value of an element if no scalar of the set has one."
    input AliasSet set;
    input Pointer<Integer> index;
    input output UnorderedMap<ComponentRef, Expression> replacements;
    input Partition.Kind kind;
  protected
    UnorderedMap<ComponentRef, Expression> to_tmp = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, Expression> to_elem = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, Expression> tmp_repl = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    AliasSet tmp_set = set;
    Pointer<Variable> tmp_ptr;
    ComponentRef cref, tmp_cref;
    Variable var;
    VariableAttributes attr;
    Integer tmp_idx = 1;
    Expression exp;
    Boolean scalar_start = List.any(list(BVariable.hasStartAttr(BVariable.getVarPointer(cr, sourceInfo()))
      for cr guard(not ComponentRef.hasSubscripts(cr)) in AliasSet.getSimpleVariables(set)), Util.id);
  algorithm
    for cr in AliasSet.getSimpleVariables(set) loop
      if ComponentRef.hasSubscripts(cr) then
        var := Pointer.access(BVariable.getVarPointer(cr, sourceInfo()));
        attr := VariableAttributes.map(Variable.getVariableAttributes(var), function attributeElement(subs = ComponentRef.subscriptsAllFlat(cr)), true);
        attr := VariableAttributes.setFixed(attr, Type.BOOLEAN(), false, true);
        if scalar_start then
          attr := VariableAttributes.removeStart(attr);
        end if;
        (tmp_ptr, tmp_cref) := BVariable.makeAuxVar(ELEMENT_STR, tmp_idx, ComponentRef.getSubscriptedType(cr), false);
        tmp_idx := tmp_idx + 1;
        var.name := tmp_cref;
        var.ty := ComponentRef.getSubscriptedType(cr);
        var.binding := Binding.UNBOUND();
        var.children := {};
        var.backendinfo := BackendInfo.setAttributes(var.backendinfo, attr, var.backendinfo.annotations);
        Pointer.update(tmp_ptr, var);
        UnorderedMap.add(cr, Expression.fromCref(tmp_cref), to_tmp);
        UnorderedMap.add(tmp_cref, Expression.fromCref(cr), to_elem);
      end if;
    end for;

    tmp_set := AliasSet.setSimpleVariables(tmp_set, list(Expression.toCref(replaceCref(Expression.fromCref(cr), to_tmp)) for cr in AliasSet.getSimpleVariables(set)));
    tmp_set := AliasSet.setSimpleEquations(tmp_set, list(replaceCrefsEquation(eqn, to_tmp) for eqn in AliasSet.getSimpleEquations(set)));
    tmp_set := AliasSet.setConstOpt(tmp_set, Util.applyOption(AliasSet.getConstOpt(set), function replaceCrefsEquation(map = to_tmp)));
    tmp_repl := createReplacementRules(tmp_set, index, tmp_repl, kind);
    for tpl in UnorderedMap.toList(tmp_repl) loop
      (cref, exp) := tpl;
      UnorderedMap.add(Expression.toCref(replaceCref(Expression.fromCref(cref), to_elem)), Expression.map(exp, function replaceCref(map = to_elem)), replacements);
    end for;
  end createElementReplacementRules;

  function removeSetEquations
    "removes the equations of a set that are replaced, all but the kept ones"
    input AliasSet set;
    input list<Pointer<Equation>> kept;
    input EquationPointers equations;
  algorithm
    for eqn in List.consOption(AliasSet.getConstOpt(set), AliasSet.getSimpleEquations(set)) loop
      if not List.any(list(referenceEq(eqn, k) for k in kept), Util.id) then
        Pointer.update(EquationPointers.getEqnByName(equations, Equation.getEqnName(eqn)), Equation.DUMMY_EQUATION());
      end if;
    end for;
  end removeSetEquations;

  function keepElementEquations
    "An element of a set with valid replacements keeps an equation of the set that only relates
    it to variables that are not replaced by element replacements, instead of a new equation for
    its replacement. The replacement is removed."
    input AliasSet set;
    input UnorderedMap<ComponentRef, Expression> set_repl;
    output list<Pointer<Equation>> kept = {};
  protected
    UnorderedSet<ComponentRef> vars = UnorderedSet.fromList(AliasSet.getSimpleVariables(set), ComponentRef.hash, ComponentRef.isEqual);
    list<ComponentRef> elements = list(Util.tuple21(tpl) for tpl guard(isElementReplacement(tpl)) in UnorderedMap.toList(set_repl));
    list<Pointer<Equation>> candidates = List.consOption(AliasSet.getConstOpt(set), AliasSet.getSimpleEquations(set)), rest;
    list<ComponentRef> crefs;
    Boolean found;
  algorithm
    for elem in elements loop
      rest := {};
      found := false;
      for eqn in candidates loop
        if not found then
          crefs := Equation.collectCrefs(Pointer.access(eqn), function Equation.collectFromSet(check_set = vars));
          found := List.isMemberOnTrue(elem, crefs, ComponentRef.isEqual) and
            not List.any(list(not ComponentRef.isEqual(cr, elem) and List.isMemberOnTrue(cr, elements, ComponentRef.isEqual) for cr in crefs), Util.id);
          if found then
            kept := eqn :: kept;
            UnorderedMap.remove(elem, set_repl);
          else
            rest := eqn :: rest;
          end if;
        else
          rest := eqn :: rest;
        end if;
      end for;
      candidates := listReverse(rest);
    end for;
  end keepElementEquations;

  function isElementPlaceholder
    input Pointer<Variable> var_ptr;
    output Boolean b = StringUtil.startsWith(ComponentRef.firstName(BVariable.getVarName(var_ptr)), ELEMENT_STR + "_");
  end isElementPlaceholder;

  function isAliasElement
    "true for a scalar element of an array of a builtin type with parameter subscripts, e.g. x[2] or x[n]"
    input ComponentRef cref;
    output Boolean b;
  protected
    Type ty = ComponentRef.getSubscriptedType(cref);
  algorithm
    b := (Type.isReal(ty) or Type.isInteger(ty) or Type.isBoolean(ty) or Type.isEnumeration(ty))
      and List.all(list(Subscript.isIndex(sub) and isParameterExpression(Subscript.toExp(sub)) for sub in ComponentRef.subscriptsAllFlat(cref)), Util.id);
  end isAliasElement;

  function attributeElement
    "the element of an attribute at the subscripts of its variable. attributes can have less
    dimensions than the variable (e.g. leading dimensions or scalar), they only get the leading subscripts."
    input output Expression exp;
    input list<Subscript> subs;
  protected
    Integer n = attributeDimensions(exp);
  algorithm
    if n > 0 then
      exp := BVariable.applySubscriptsSimplify(List.firstN(subs, min(n, listLength(subs))), exp);
    end if;
  end attributeElement;

  function attributeDimensions
    "the number of dimensions of an attribute expression. literal arrays and array constructors
    are counted from their structure, since their type can be the element type."
    input Expression exp;
    output Integer n;
  algorithm
    n := match exp
      local
        Call call;
      case Expression.ARRAY() then 1 + (if arrayEmpty(exp.elements) then 0 else attributeDimensions(arrayGet(exp.elements, 1)));
      case Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR()) then listLength(call.iters) + attributeDimensions(call.exp);
      else Type.dimensionCount(Expression.typeOf(exp));
    end match;
  end attributeDimensions;

  function replaceCref
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> map;
  algorithm
    exp := match exp
      case Expression.CREF() then UnorderedMap.getOrDefault(exp.cref, map, exp);
      else exp;
    end match;
  end replaceCref;

  function replaceCrefsEquation
    input Pointer<Equation> eqn;
    input UnorderedMap<ComponentRef, Expression> map;
    output Pointer<Equation> new_eqn = Pointer.create(Equation.map(Pointer.access(eqn), function replaceCref(map = map)));
  end replaceCrefsEquation;

  function applyReplacements
    "applies the replacements to all equations and variable bindings and returns the changed equations"
    input EquationPointers equations;
    input VarData varData;
    input UnorderedMap<ComponentRef, Expression> replacements;
    output list<Pointer<Equation>> changed;
  algorithm
    changed := Replacements.applySimple(equations, varData, replacements);
    changed := replaceAliasRecords(equations, replacements, changed);
  end applyReplacements;

  function aliasFollowUp
    "Replacements can simplify equations to new alias equations (e.g. x.re = 0.0 * L).
    The changed equations are simplified and checked for new alias until no new alias is found."
    input EquationPointers all_equations;
    input VarData varData;
    input VariablePointers variables;
    input EquationPointers equations "remaining equations";
    input Pointer<Integer> uniqueIndex;
    input String context;
    input UnorderedMap<ComponentRef, Expression> replacements "already applied, updated";
    input list<Pointer<Equation>> changed "equations changed by the replacements";
    input output list<Pointer<Equation>> auxEquations;
    input UnorderedSet<ComponentRef> alias_records;
    input Partition.Kind kind;
    input Pointer<list<Pointer<Variable>>> acc_discrete_states;
    input Pointer<list<Pointer<Variable>>> acc_previous;
  protected
    UnorderedMap<ComponentRef, ExceptionKind> exceptionMap = exceptions(all_equations);
    UnorderedMap<ComponentRef, Expression> repl;
    list<Pointer<Equation>> changed_eqns = changed, aux;
    Pointer<list<Pointer<Equation>>> aux_ptr;
    EquationPointers candidates, aux_eqns;
  algorithm
    while not listEmpty(changed_eqns) loop
      changed_eqns := filterEquations(changed_eqns, all_equations);
      simplifyEquations(changed_eqns, acc_discrete_states, acc_previous);
      candidates := EquationPointers.fromList(filterEquations(changed_eqns, equations));
      if EquationPointers.size(candidates) == 0 then break; end if;
      candidates := EquationPointers.map(candidates, function filterExceptionsEquation(acc = exceptionMap));
      (repl, _) := aliasCausalizePre(variables, candidates, kind, uniqueIndex, context, alias_records, false);
      aux_ptr := Pointer.create({});
      repl := checkReplacements(repl, exceptionMap, uniqueIndex, function updateAuxEquationPre(auxEquations = aux_ptr), kind, not UnorderedMap.isEmpty(repl));
      aux := Pointer.access(aux_ptr);

      // the auxiliary equations are not part of eqData yet
      aux_eqns := EquationPointers.fromList(auxEquations);
      _ := EquationPointers.mapExp(aux_eqns, function Replacements.applySimpleExp(replacements = repl), SOME(function Replacements.applySimpleCref(replacements = repl)));
      replaceAliasRecordsEquations(aux_eqns, repl);
      auxEquations := listAppend(aux, auxEquations);
      changed_eqns := applyReplacements(all_equations, varData, repl);
      for cref in UnorderedMap.keyList(replacements) loop
        UnorderedMap.add(cref, Expression.map(UnorderedMap.getOrFail(cref, replacements), function Replacements.applySimpleExp(replacements = repl)), replacements);
      end for;
      for cref in UnorderedMap.keyList(repl) loop
        UnorderedMap.add(cref, UnorderedMap.getOrFail(cref, repl), replacements);
      end for;
    end while;
  end aliasFollowUp;

  function filterEquations
    "the unique non-dummy equations that are part of the given equations"
    input list<Pointer<Equation>> eqns;
    input EquationPointers equations;
    output list<Pointer<Equation>> filtered = {};
  protected
    UnorderedSet<ComponentRef> names = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    ComponentRef name;
  algorithm
    for eq_ptr in eqns loop
      if not Equation.isDummy(Pointer.access(eq_ptr)) then
        name := Equation.getEqnName(eq_ptr);
        if UnorderedMap.contains(name, equations.map) and not UnorderedSet.contains(name, names) then
          UnorderedSet.add(name, names);
          filtered := eq_ptr :: filtered;
        end if;
      end if;
    end for;
  end filterEquations;

  function simplifyEquations
    input list<Pointer<Equation>> equations;
    input Pointer<list<Pointer<Variable>>> acc_discrete_states;
    input Pointer<list<Pointer<Variable>>> acc_previous;
  algorithm
    for eq_ptr in equations loop
      if not Equation.isDummy(Pointer.access(eq_ptr)) then
        Pointer.update(eq_ptr, Equation.simplify(Pointer.access(eq_ptr), getInstanceName(), "", acc_discrete_states, acc_previous));
      end if;
    end for;
    // lhs of removed when-equations are parameters for the following alias runs
    for var in Pointer.access(acc_discrete_states) loop
      BVariable.setVarKind(var, VariableKind.PARAMETER(NONE()));
    end for;
  end simplifyEquations;

  function findSimpleEquation
    "Checks if the equation is simple and adds it to the correct set in the hashTable."
    input Pointer<Equation> eq_ptr;
    input output UnorderedMap<ComponentRef, SetPtr> map;
    input Boolean isPost;
    output Boolean delete = false;
    input UnorderedSet<ComponentRef> alias_records "records of simple record equations";
  protected
    Equation eq;
    CrefTpl crefTpl = EMPTY_CREF_TPL;
  algorithm
    eq := forToFullArrayEquation(Pointer.access(eq_ptr));
    crefTpl := match eq
      case BEquation.SCALAR_EQUATION() guard(isSimpleExp(eq.lhs) and isSimpleExp(eq.rhs)) algorithm
        crefTpl := Expression.fold(eq.rhs, function findCrefs(isPost = isPost), crefTpl);
        crefTpl := Expression.fold(eq.lhs, function findCrefs(isPost = isPost), crefTpl);
      then crefTpl;

      // an array variable and a scalar are not aliases, even if the array has only one element:
      // replacing the array by the scalar breaks the array expressions it is used in
      case BEquation.ARRAY_EQUATION() guard(isSimpleExp(eq.lhs) and isSimpleExp(eq.rhs) and sameArrayness(eq.lhs, eq.rhs)) algorithm
        crefTpl := Expression.fold(eq.rhs, function findCrefs(isPost = isPost), crefTpl);
        crefTpl := Expression.fold(eq.lhs, function findCrefs(isPost = isPost), crefTpl);
      then crefTpl;

      case BEquation.RECORD_EQUATION() guard(isSimpleExp(eq.lhs) and isSimpleExp(eq.rhs)) algorithm
        crefTpl := Expression.fold(eq.rhs, function findCrefs(isPost = isPost), crefTpl);
        crefTpl := Expression.fold(eq.lhs, function findCrefs(isPost = isPost), crefTpl);
      then crefTpl;

      else crefTpl;
    end match;

    // record elements are only removed if they belong to function alias records that are no
    // aliases themselves and are bound to a constant or parameter (e.g. $FUN_1.re = 0.0)
    if List.any(crefTpl.cr_lst, isRecordElement) and (listLength(crefTpl.cr_lst) > 1
       or not List.all(crefTpl.cr_lst, isFunctionAliasElement) or containsTime(eq)
       or List.any(crefTpl.cr_lst, function hasAliasRecord(alias_records = alias_records))) then
      crefTpl := EMPTY_CREF_TPL;
    end if;

    // time has no value reference in an FMU
    if Flags.getConfigBool(Flags.BUILDING_FMU) and not listEmpty(crefTpl.cr_lst) and containsTime(eq) then
      crefTpl := EMPTY_CREF_TPL;
    end if;

    // the start value of a fixed discrete-time variable v is the value of pre(v), and
    // pre(v) does not have to fulfil the alias equation at initialization, MLS 3.7 section 8.6
    if List.any(crefTpl.cr_lst, isFixedDiscreteCref) then
      crefTpl := EMPTY_CREF_TPL;
    end if;

    // no alias between an Integer variable and a Real expression: replacing the Integer variable changes its type
    if List.any(crefTpl.cr_lst, isIntegerCref) and Type.isReal(Type.arrayElementType(Equation.getType(eq))) then
      crefTpl := EMPTY_CREF_TPL;
    end if;

    (map, delete) := match crefTpl
      local
        SetPtr set_ptr, set1_ptr, set2_ptr;
        AliasSet set, set1, set2;
        ComponentRef cr1, cr2;
        Pointer<Equation> new_eq_ptr;
        list<ComponentRef> set1_simple_variables, set2_simple_variables;

      // one variable is connected to a parameter or constant
      case CREF_TPL(cr_lst = {cr1}) algorithm
        if not UnorderedMap.contains(cr1, map) then
          // the variable does not belong to a set -> create new one
          set := PRE_SET({cr1}, {}, SOME(Pointer.create(eq)));
          UnorderedMap.add(cr1, Pointer.create(set), map);
        else
          // it already belongs to a set, try to update it and throw error if there already is a const binding
          set_ptr := UnorderedMap.getOrFail(cr1, map);
          set := Pointer.access(set_ptr);
          if isSome(AliasSet.getConstOpt(set)) then
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed to add Equation:\n"
              + Equation.toString(eq) + "\n because the set already contains a constant binding.
              Overdetermined Set!:" + AliasSet.toString(set)});
            fail();
          else
            set := AliasSet.setConstOpt(set, SOME(Pointer.create(eq)));
            Pointer.update(set_ptr, set);
          end if;
        end if;
      then (map, true);

      // two variable crefs are connected by a simple equation
      case CREF_TPL(cr_lst = {cr1, cr2}) algorithm
        if (UnorderedMap.contains(cr1, map) and UnorderedMap.contains(cr2, map)) then
          // Merge sets
          set1_ptr := UnorderedMap.getOrFail(cr1, map);
          set2_ptr := UnorderedMap.getOrFail(cr2, map);
          set1 := Pointer.access(set1_ptr);

          if referenceEq(set1_ptr, set2_ptr) then
            // check if there is a constant binding
            if isSome(AliasSet.getConstOpt(set1)) then
              set2 := Pointer.access(set2_ptr);
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed to merge following sets " +
                "because they would create a loop and both have a constant binding. This would create an underdetermined Set!:\n\n" +
                "Trying to merge: " + Equation.toString(eq) + "\n\n" +
                AliasSet.toString(set1) + "\n" + AliasSet.toString(set2)});
            end if;
            // add eq to set1
            new_eq_ptr := Pointer.create(eq);
            set1 := AliasSet.setSimpleEquations(set1, new_eq_ptr :: AliasSet.getSimpleEquations(set1));
            // update pointer of set1 -> set1
            Pointer.update(set1_ptr, set1);

          else
            set2 := Pointer.access(set2_ptr);
            set := EMPTY_PRE_SET;
            if (isSome(AliasSet.getConstOpt(set1)) and isSome(AliasSet.getConstOpt(set2))) then
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed to merge following sets " +
                  "because both have a constant binding. This would create an overdetermined Set!:\n\n" +
                  AliasSet.toString(set1) + "\n" + AliasSet.toString(set2)});
              fail();
            elseif isSome(AliasSet.getConstOpt(set1)) then
              set := AliasSet.setConstOpt(set, AliasSet.getConstOpt(set1));
            elseif isSome(AliasSet.getConstOpt(set2)) then
              AliasSet.setConstOpt(set, AliasSet.getConstOpt(set2));
            end if;

            // try to append the shorter to the longer lists
            if List.compareLength(AliasSet.getSimpleEquations(set1), AliasSet.getSimpleEquations(set2)) > 0 then
              set := AliasSet.setSimpleEquations(set, Pointer.create(eq) :: Dangerous.listAppendDestroy(AliasSet.getSimpleEquations(set2), AliasSet.getSimpleEquations(set1)));
            else
              set := AliasSet.setSimpleEquations(set, Pointer.create(eq) :: Dangerous.listAppendDestroy(AliasSet.getSimpleEquations(set1), AliasSet.getSimpleEquations(set2)));
            end if;

            // try to change as few pointer entries as possible
            if List.compareLength(AliasSet.getSimpleVariables(set1), AliasSet.getSimpleVariables(set2)) > 0 then
              set := AliasSet.setSimpleVariables(set, Dangerous.listAppendDestroy(AliasSet.getSimpleVariables(set2), AliasSet.getSimpleVariables(set1)));
              Pointer.update(set1_ptr, set);
              set2_simple_variables := AliasSet.getSimpleVariables(set2);
              for cr in set2_simple_variables loop
                UnorderedMap.add(cr, set1_ptr, map);
              end for;
            else
              set := AliasSet.setSimpleVariables(set, Dangerous.listAppendDestroy(AliasSet.getSimpleVariables(set2), AliasSet.getSimpleVariables(set1)));
              Pointer.update(set2_ptr, set);
              set1_simple_variables := AliasSet.getSimpleVariables(set1);
              for cr in set1_simple_variables loop
                UnorderedMap.add(cr, set2_ptr, map);
              end for;
            end if;
          end if;
        elseif UnorderedMap.contains(cr1, map) then
          // Update set
          set_ptr := UnorderedMap.getOrFail(cr1, map);
          set := Pointer.access(set_ptr);
          // add cr2 to variables and add new equation pointer
          set := AliasSet.setSimpleVariables(set, cr2 :: AliasSet.getSimpleVariables(set));
          set := AliasSet.setSimpleEquations(set, Pointer.create(eq) :: AliasSet.getSimpleEquations(set));
          Pointer.update(set_ptr, set);
          // add new hash entry for c2
          UnorderedMap.add(cr2, set_ptr, map);
        elseif UnorderedMap.contains(cr2, map) then
          // Update set
          set_ptr := UnorderedMap.getOrFail(cr2, map);
          set := Pointer.access(set_ptr);
          // add cr1 to variables and add new equation pointer
          set := AliasSet.setSimpleVariables(set, cr1 :: AliasSet.getSimpleVariables(set));
          set := AliasSet.setSimpleEquations(set, Pointer.create(eq) :: AliasSet.getSimpleEquations(set));
          Pointer.update(set_ptr, set);
          // add new hash entry for c1
          UnorderedMap.add(cr1, set_ptr, map);
        else
          // create new set
          if isPost then
            set := POST_SET({cr1, cr2}, NONE(), SOME(BVariable.getVarPointer(cr1, sourceInfo())));
            set_ptr := Pointer.create(set);
            UnorderedMap.add(cr1, set_ptr, map);
          else
            // add both variables and add new equation pointer
            set := PRE_SET({cr1, cr2}, {Pointer.create(eq)}, NONE());
            set_ptr := Pointer.create(set);
            // add new hash entry for both variables
            UnorderedMap.add(cr1, set_ptr, map);
            UnorderedMap.add(cr2, set_ptr, map);
          end if;
        end if;
      then (map, true);

      // no replacements can be done with this equation
      else (map, false);
    end match;
  end findSimpleEquation;

  function forToFullArrayEquation
    "Converts a for equation into the array equation of the full variables if it is
    equivalent to it, e.g. for i in 1:n loop a[i].x = b[i].y; end for; -> a.x = b.y;
    All array crefs need the same subscripts, consisting of each iterator exactly once
    (and whole dimensions) and each iterator has to cover its full dimension.
    Otherwise the equation is returned unchanged."
    input output Equation eq;
  protected
    list<ComponentRef> names;
    list<Expression> ranges;
    list<Option<Iterator>> maps;
    UnorderedMap<ComponentRef, Expression> iter_sizes = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    Pointer<Option<list<Subscript>>> subs_ptr = Pointer.create(NONE());
    Pointer<Boolean> ok_ptr = Pointer.create(true);
    Pointer<Option<Type>> ty_ptr = Pointer.create(NONE());
    Expression lhs, rhs;
  algorithm
    (lhs, rhs) := match eq
      case Equation.FOR_EQUATION(body = {Equation.SCALAR_EQUATION(lhs = lhs, rhs = rhs)}) then (lhs, rhs);
      case Equation.FOR_EQUATION(body = {Equation.ARRAY_EQUATION(lhs = lhs, rhs = rhs)}) then (lhs, rhs);
      else algorithm return; then (Expression.EMPTY(Type.UNKNOWN()), Expression.EMPTY(Type.UNKNOWN()));
    end match;

    // all iterators have to be plain ranges starting at one with step one
    (names, ranges, maps) := Iterator.getFrames(Equation.getForIterator(eq));
    for tpl in List.zip3(names, ranges, maps) loop
      _ := match tpl
        local
          ComponentRef name;
          Expression range;
        // the stop may be symbolic, e.g. the parameter of a resizable dimension
        case (name, range as Expression.RANGE(start = Expression.INTEGER(1)), NONE())
          guard(isNone(range.step) or Expression.isOne(Util.getOption(range.step))) algorithm
          if Expression.isInteger(range.stop) and Expression.integerValue(range.stop) < 1 then return; end if;
          UnorderedMap.add(name, range.stop, iter_sizes);
        then ();
        else algorithm return; then ();
      end match;
    end for;

    // check all crefs and replace them by the full variables
    lhs := Expression.map(lhs, function fullVariableCref(iter_sizes = iter_sizes, subs_ptr = subs_ptr, ok_ptr = ok_ptr, ty_ptr = ty_ptr));
    rhs := Expression.map(rhs, function fullVariableCref(iter_sizes = iter_sizes, subs_ptr = subs_ptr, ok_ptr = ok_ptr, ty_ptr = ty_ptr));
    if not Pointer.access(ok_ptr) or isNone(Pointer.access(subs_ptr)) then return; end if;
    // iterators must not be used outside of the subscripts
    if Expression.contains(lhs, function isIteratorCref(iter_sizes = iter_sizes))
      or Expression.contains(rhs, function isIteratorCref(iter_sizes = iter_sizes)) then return; end if;
    lhs := Expression.map(lhs, Expression.repairOperator);
    rhs := Expression.map(rhs, Expression.repairOperator);
    // every iterator has to be used
    if listLength(List.filterOnTrue(Util.getOption(Pointer.access(subs_ptr)), Subscript.isIndex)) <> UnorderedMap.size(iter_sizes) then return; end if;

    eq := Equation.ARRAY_EQUATION(Util.getOption(Pointer.access(ty_ptr)), lhs, rhs, Equation.getSource(eq), Equation.getAttributes(eq), NONE());
  end forToFullArrayEquation;

  function isIteratorCref
    input Expression exp;
    input UnorderedMap<ComponentRef, Expression> iter_sizes;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then UnorderedMap.contains(exp.cref, iter_sizes);
      else false;
    end match;
  end isIteratorCref;

  function isFullIteratorSubscript
    "true if the subscript is whole or an iterator that covers the full dimension"
    input Subscript sub;
    input Dimension dim;
    input UnorderedMap<ComponentRef, Expression> iter_sizes;
    output Boolean b;
  algorithm
    b := match sub
      local
        ComponentRef iter;
        Expression range;
        Integer start, step, stop;
      case Subscript.WHOLE() then true;
      case Subscript.SLICE(slice = range as Expression.RANGE()) guard(Expression.isLiteral(range) and Dimension.isKnown(dim)) algorithm
        (start, step, stop) := Expression.getIntegerRange(range, false);
      then start == 1 and step == 1 and stop == Dimension.size(dim);
      case Subscript.INDEX(index = Expression.CREF(cref = iter))
        guard(UnorderedMap.contains(iter, iter_sizes) and Dimension.isKnown(dim))
      then Expression.isEqual(Dimension.sizeExp(dim), UnorderedMap.getSafe(iter, iter_sizes, sourceInfo()));
      else false;
    end match;
  end isFullIteratorSubscript;

  function fullVariableCref
    "helper for forToFullArrayEquation. Replaces subscripted crefs by the full variable
    and checks that all of them are subscripted the same way and that no iterator is used otherwise."
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> iter_sizes;
    input Pointer<Option<list<Subscript>>> subs_ptr;
    input Pointer<Boolean> ok_ptr;
    input Pointer<Option<Type>> ty_ptr;
  protected
    list<Subscript> subs;
    list<Dimension> dims;
    Pointer<Variable> var_ptr;
    ComponentRef name;
    Type ty;
    Boolean ok;
  algorithm
    if not Pointer.access(ok_ptr) then return; end if;
    exp := match exp
      // iterators are checked after all crefs are replaced (they are also mapped inside of subscripts)
      case Expression.CREF() guard(UnorderedMap.contains(exp.cref, iter_sizes)) then exp;

      case Expression.CREF() guard(ComponentRef.isTime(exp.cref) or not ComponentRef.hasSubscripts(exp.cref)) algorithm
        // unsubscripted crefs have to be scalar, array variables have to be subscripted by the iterators
        if Type.isArray(exp.ty) then
          Pointer.update(ok_ptr, false);
        end if;
      then exp;

      case Expression.CREF() algorithm
        var_ptr := BVariable.getVarPointer(exp.cref, sourceInfo());
        name    := BVariable.getVarName(var_ptr);
        ty      := ComponentRef.getSubscriptedType(name);
        dims    := Type.arrayDims(ty);
        subs    := ComponentRef.subscriptsAllWithWholeFlat(exp.cref);
        ok      := listLength(subs) == listLength(dims);
        // each subscript is either whole or an iterator of the full dimension size
        if ok then
          ok := List.all(list(isFullIteratorSubscript(sub, dim, iter_sizes) threaded for sub in subs, dim in dims), Util.id);
        end if;
        // all array crefs have the same subscripts and types
        if ok then
          ok := match Pointer.access(subs_ptr)
            local
              list<Subscript> subs2;
            case SOME(subs2) then List.isEqualOnTrue(subs, subs2, Subscript.isEqual)
                                  and Type.isEqual(ty, Util.getOption(Pointer.access(ty_ptr)));
            else algorithm
              // each iterator only once
              ok := listLength(List.uniqueOnTrue(List.filterOnTrue(subs, Subscript.isIndex), Subscript.isEqual)) == listLength(List.filterOnTrue(subs, Subscript.isIndex));
              Pointer.update(subs_ptr, SOME(subs));
              Pointer.update(ty_ptr, SOME(ty));
            then ok;
          end match;
        end if;
        Pointer.update(ok_ptr, ok);
      then Expression.fromCref(name);

      // constant arrays subscripted by the iterators, e.g. {1.0, 0.0, -1.0}[i] or {{1, 2}, {3, 4}}[i]
      case Expression.SUBSCRIPTED_EXP(split = false) guard(not Expression.contains(exp.exp, Expression.isCref)) algorithm
        ty   := Expression.typeOf(exp.exp);
        dims := Type.arrayDims(ty);
        subs := exp.subscripts;
        ok   := listLength(subs) <= listLength(dims) and List.all(subs, Subscript.isIndex);
        if ok then
          // the dimensions without subscript as in ComponentRef.subscriptsAllWithWholeFlat
          subs := listAppend(exp.subscripts, list(Subscript.SLICE(Expression.makeRange(Expression.INTEGER(1), NONE(), Dimension.sizeExp(d)))
            for d in List.stripN(dims, listLength(subs))));
          ok := List.all(list(isFullIteratorSubscript(sub, dim, iter_sizes) threaded for sub in subs, dim in dims), Util.id);
        end if;
        if ok then
          ok := match Pointer.access(subs_ptr)
            local
              list<Subscript> subs2;
            case SOME(subs2) then List.isEqualOnTrue(subs, subs2, Subscript.isEqual);
            else algorithm
              Pointer.update(subs_ptr, SOME(subs));
              Pointer.update(ty_ptr, SOME(ty));
            then listLength(List.uniqueOnTrue(exp.subscripts, Subscript.isEqual)) == listLength(exp.subscripts);
          end match;
        end if;
        Pointer.update(ok_ptr, ok);
      then exp.exp;

      else exp;
    end match;
  end fullVariableCref;

  function aliasRecords
    input EquationPointers equations;
    output UnorderedSet<ComponentRef> alias_records = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    EquationPointers.mapPtr(equations, function collectAliasRecords(records = alias_records));
  end aliasRecords;

  function collectAliasRecords
    "the records of simple record equations a = b"
    input output Pointer<Equation> eq_ptr;
    input UnorderedSet<ComponentRef> records;
  algorithm
    () := match Pointer.access(eq_ptr)
      local
        ComponentRef cref1, cref2;
      case BEquation.RECORD_EQUATION(lhs = Expression.CREF(cref = cref1), rhs = Expression.CREF(cref = cref2)) algorithm
        UnorderedSet.add(cref1, records);
        UnorderedSet.add(cref2, records);
      then ();
      else ();
    end match;
  end collectAliasRecords;

  function hasAliasRecord
    "true if one of the records the element belongs to is in a simple record equation"
    input ComponentRef cref;
    input UnorderedSet<ComponentRef> alias_records;
    output Boolean b = false;
  protected
    Option<Pointer<Variable>> parent = BVariable.getParent(BVariable.getVarPointer(cref, sourceInfo()));
  algorithm
    while isSome(parent) and not b loop
      b := UnorderedSet.contains(BVariable.getVarName(Util.getOption(parent)), alias_records);
      parent := BVariable.getParent(Util.getOption(parent));
    end while;
  end hasAliasRecord;

  function containsTime
    input Equation eq;
    output Boolean b;
  algorithm
    b := match eq
      case BEquation.SCALAR_EQUATION() then Expression.contains(eq.lhs, Expression.isTime) or Expression.contains(eq.rhs, Expression.isTime);
      case BEquation.ARRAY_EQUATION()  then Expression.contains(eq.lhs, Expression.isTime) or Expression.contains(eq.rhs, Expression.isTime);
      case BEquation.RECORD_EQUATION() then Expression.contains(eq.lhs, Expression.isTime) or Expression.contains(eq.rhs, Expression.isTime);
      else true;
    end match;
  end containsTime;

  function isFunctionAliasElement
    input ComponentRef cref;
    output Boolean b = BVariable.isFunctionAliasOrElement(BVariable.getVarPointer(cref, sourceInfo()));
  end isFunctionAliasElement;

  function isRecordElement
    input ComponentRef cref;
    output Boolean b = isSome(BVariable.getParent(BVariable.getVarPointer(cref, sourceInfo())));
  end isRecordElement;

  function isFixedDiscreteCref
    input ComponentRef cref;
    output Boolean b;
  protected
    Pointer<Variable> var = BVariable.getVarPointer(cref, sourceInfo());
  algorithm
    b := (BVariable.isDiscrete(var) or BVariable.isDiscreteState(var)) and BVariable.isFixed(var);
  end isFixedDiscreteCref;

  function isIntegerCref
    input ComponentRef cref;
    output Boolean b = Type.isInteger(Type.arrayElementType(ComponentRef.getSubscriptedType(cref)));
  end isIntegerCref;

  function replaceAliasRecords
    "replaces records with replaced fields by the record of the replacements (updates the equation pointers)"
    input EquationPointers equations;
    input UnorderedMap<ComponentRef, Expression> replacements;
    input output list<Pointer<Equation>> changed;
  protected
    UnorderedMap<ComponentRef, Expression> records = recordReplacements(replacements);
  algorithm
    if not UnorderedMap.isEmpty(records) then
      (_, changed) := EquationPointers.mapExp(equations, function replaceRecordCref(records = records), changed = changed);
    end if;
  end replaceAliasRecords;

  function replaceAliasRecordsEquations
    input EquationPointers equations;
    input UnorderedMap<ComponentRef, Expression> replacements;
  protected
    UnorderedMap<ComponentRef, Expression> records = recordReplacements(replacements);
  algorithm
    if not UnorderedMap.isEmpty(records) then
      _ := EquationPointers.mapExp(equations, function replaceRecordCref(records = records));
    end if;
  end replaceAliasRecordsEquations;

  function recordReplacements
    "the records with replaced fields"
    input UnorderedMap<ComponentRef, Expression> replacements;
    output UnorderedMap<ComponentRef, Expression> records = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    Option<Pointer<Variable>> parent;
    Pointer<Variable> record_var;
  algorithm
    for cref in UnorderedMap.keyList(replacements) loop
      parent := BVariable.getParent(BVariable.getVarPointer(cref, sourceInfo()));
      while isSome(parent) loop
        SOME(record_var) := parent;
        UnorderedMap.tryAdd(BVariable.getVarName(record_var), recordReplacement(record_var, replacements), records);
        parent := BVariable.getParent(record_var);
      end while;
    end for;
  end recordReplacements;

  function recordReplacement
    "the record of the replaced fields"
    input Pointer<Variable> var;
    input UnorderedMap<ComponentRef, Expression> replacements;
    output Expression exp;
  protected
    ComponentRef name = BVariable.getVarName(var);
    list<Pointer<Variable>> children = BVariable.getRecordChildren(var);
    Type ty;
  algorithm
    if listEmpty(children) then
      exp := UnorderedMap.getOrDefault(name, replacements, Expression.fromCref(name));
    else
      ty := Variable.typeOf(Pointer.access(var));
      exp := Expression.RECORD(InstNode.fullPath(Type.complexNode(Type.arrayElementType(ty))), ty,
        list(recordReplacement(child, replacements) for child in children));
    end if;
  end recordReplacement;

  function replaceRecordCref
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> records;
  protected
    Option<Expression> record_exp;
    list<Subscript> subs;
  algorithm
    exp := match exp
      case Expression.CREF() algorithm
        record_exp := UnorderedMap.get(ComponentRef.stripSubscriptsAll(exp.cref), records);
        if isSome(record_exp) then
          subs := ComponentRef.subscriptsAllFlat(exp.cref);
          record_exp := subscriptRecord(Util.getOption(record_exp), subs);
        end if;
      then Util.getOptionOrDefault(record_exp, exp);
      else exp;
    end match;
  end replaceRecordCref;

  function subscriptRecord
    "applies the subscripts of a record cref to its replacement. records of fields only for
    scalar records or all dimensions subscripted by indices"
    input Expression exp;
    input list<Subscript> subs;
    output Option<Expression> sub_exp;
  protected
    list<Option<Expression>> elements;
  algorithm
    sub_exp := match exp
      case Expression.RECORD() guard(listLength(subs) == Type.dimensionCount(exp.ty) and List.all(subs, Subscript.isIndex)) algorithm
        elements := list(subscriptRecord(e, subs) for e in exp.elements);
      then if List.all(elements, isSome) then SOME(Expression.RECORD(exp.path, Type.arrayElementType(exp.ty), list(Util.getOption(e) for e in elements))) else NONE();
      case Expression.RECORD() then NONE();
      else SOME(Expression.applySubscripts(subs, exp, true));
    end match;
  end subscriptRecord;

  function findCrefs "BB, kabdelhak
  looks for variable crefs in Expressions, if more than 2 are found stop searching
  also stop if complex structures appear, e.g. IFEXP
  "
    input Expression exp;
    input output CrefTpl tpl;
    input Boolean isPost;
  algorithm
    tpl := match exp

      case _ guard(not tpl.cont) then FAILED_CREF_TPL;

      // time, parameter or constant found (nothing happens)
      case Expression.CREF()
        guard((BVariable.isParamOrConst(BVariable.getVarPointer(exp.cref, sourceInfo())) and not hasVariableSubscript(exp.cref))
          or ComponentRef.isTime(exp.cref)
          or Variable.isTopLevelInput(BVariable.getVar(exp.cref, sourceInfo())))
      then tpl;

      // do not handle state and previous alias in post causalization
      case Expression.CREF()
        guard(isPost and (BVariable.isState(BVariable.getVarPointer(exp.cref, sourceInfo())) or BVariable.isPrevious(BVariable.getVarPointer(exp.cref, sourceInfo()))))
      then FAILED_CREF_TPL;

      // fail for the variables of interest of data reconciliation, they are inputs too
      case Expression.CREF()
        guard(DataReconciliation.isVariableOfInterest(BVariable.getVarPointer(exp.cref, sourceInfo())))
      then FAILED_CREF_TPL;

      // variable found
      // 1. not time and not param or const
      // 2. less than two previous variables
      // 3. if it is an array, it has to be the full array or a scalar element (createElementReplacementRules)
      case Expression.CREF()
        guard((tpl.varCount < 2) and (not ComponentRef.hasSubscripts(exp.cref) or isAliasElement(exp.cref)))
        algorithm
          // add the variable to the list and bump var count
          tpl.cr_lst := exp.cref :: tpl.cr_lst;
          tpl.varCount := tpl.varCount + 1;
      then tpl;

      // set the continue attribute to false if any fail case is met
      case _ guard(findCrefsFail(exp)) then FAILED_CREF_TPL;

      else tpl;
    end match;
  end findCrefs;

  function hasVariableSubscript
    "true for a parameter element selected by a variable, e.g. p[i] with discrete i"
    input ComponentRef cref;
    output Boolean b = List.any(list(Expression.contains(Subscript.toExp(sub), isVariableCref)
      for sub guard(not Subscript.isWhole(sub)) in ComponentRef.subscriptsAllFlat(cref)), Util.id);
  end hasVariableSubscript;

  function isElementReplacement
    input tuple<ComponentRef, Expression> replacement;
    output Boolean b = ComponentRef.hasSubscripts(Util.tuple21(replacement)) or Expression.contains(Util.tuple22(replacement), isVariableElement);
  end isElementReplacement;

  function isVariableElement
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then ComponentRef.hasSubscripts(exp.cref) and isVariableCref(exp);
      else false;
    end match;
  end isVariableElement;

  function isVariableCref
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() guard(not (ComponentRef.isIterator(exp.cref) or ComponentRef.isTime(exp.cref)))
        then not BVariable.isParamOrConst(BVariable.getVarPointer(exp.cref, sourceInfo()));
      else false;
    end match;
  end isVariableCref;

  function findCrefsFail
    "finds all failing cases to stop searching for simple crefs.
    also fails for crefs because viable cases have to be caught
    before invoking this function in findCrefs().
    ToDo: Discuss and find all failing cases"
    input Expression exp;
    output Boolean cont;
  algorithm
    cont := match exp
      case Expression.CREF()      then true;
      case Expression.RELATION()  then true;
      case Expression.IF()        then true;
      case Expression.CALL()      then true;
      case Expression.RECORD()    then true;
                                  else false;
    end match;
  end findCrefsFail;

  function sameArrayness
    "true if both expressions are arrays or both are scalars"
    input Expression exp1;
    input Expression exp2;
    output Boolean same = Type.isArray(Expression.typeOf(exp1)) == Type.isArray(Expression.typeOf(exp2));
  end sameArrayness;

public
  function isSimpleExp
    "checks if an expression can be considered simple."
    input Expression exp;
    input output Boolean simple = true;
    output Integer num_cref = 0;
  algorithm
    if not simple then return; end if;
    (simple, num_cref) := match exp
      local
        Integer num_cref_tmp;

      case Expression.INTEGER()   then (true, 0);
      case Expression.REAL()      then (true, 0);
      case Expression.BOOLEAN()   then (true, 0);
      case Expression.STRING()    then (true, 0);
      case Expression.CREF()      then (true, 1);
      case Expression.ARRAY() guard(Expression.isLiteral(exp)) then (true, 0);
      // TODO what about parameters in the denominator, they could be zero, (alias strictness?)
      //case Expression.CREF()      then (true, if ComponentRef.variability(exp.cref) > Variability.NON_STRUCTURAL_PARAMETER then 1 else 0);

      case Expression.CAST()      then isSimpleExp(exp.exp);

      case Expression.UNARY() algorithm
        (simple, num_cref) := isSimpleExp(exp.exp);
        simple := if simple then checkOp(exp.operator, num_cref) else false;
      then (simple, num_cref);

      case Expression.LUNARY() algorithm
        (simple, num_cref) := isSimpleExp(exp.exp);
        simple := if simple then checkOp(exp.operator, num_cref) else false;
      then (simple, num_cref);

      case Expression.BINARY() algorithm
        (simple, num_cref) := isSimpleExp(exp.exp2);
        // 1/x is not considered simple
        if Operator.getMathClassification(exp.operator) == NFOperator.MathClassification.DIVISION and num_cref <> 0 then simple := false; return; end if;
        (simple, num_cref_tmp) := isSimpleExp(exp.exp1, simple);
        num_cref := num_cref + num_cref_tmp;
        simple := if simple then checkOp(exp.operator, num_cref) and knownArrayFactors(exp.operator, {exp.exp1, exp.exp2}) else false;
      then (simple, num_cref);

      case Expression.LBINARY() algorithm
        (simple, num_cref) := isSimpleExp(exp.exp1);
        (simple, num_cref_tmp) := isSimpleExp(exp.exp2, simple);
        num_cref := num_cref + num_cref_tmp;
        simple := if simple then checkOp(exp.operator, num_cref) else false;
      then (simple, num_cref);

      case Expression.MULTARY() algorithm
        for arg in exp.inv_arguments loop
          (simple, num_cref_tmp) := isSimpleExp(arg, simple);
          if not simple then return; end if;
          num_cref := num_cref + num_cref_tmp;
        end for;
        // 1/x is not considered simple
        if Operator.getMathClassification(exp.operator) == NFOperator.MathClassification.MULTIPLICATION and num_cref <> 0 then simple := false; return; end if;
        for arg in exp.arguments loop
          (simple, num_cref_tmp) := isSimpleExp(arg, simple);
          if not simple then return; end if;
          num_cref := num_cref + num_cref_tmp;
        end for;
        simple := if simple then checkOp(exp.operator, num_cref) and knownArrayFactors(exp.operator, exp.arguments) else false;
      then (simple, num_cref);

      else (false, num_cref);
    end match;
  end isSimpleExp;

protected
  function knownArrayFactors
    "array-scalar products are only simple if they are known, e.g. not z = c * w or z = 2 * u"
    input Operator op;
    input list<Expression> factors;
    output Boolean b = true;
  algorithm
    if Operator.getSizeClassification(op) == NFOperator.SizeClassification.SCALAR_ARRAY or Operator.getSizeClassification(op) == NFOperator.SizeClassification.ARRAY_SCALAR then
      for f in factors loop
        if Expression.contains(f, isNonParameterCref) then
          b := false;
          return;
        end if;
      end for;
    end if;
  end knownArrayFactors;

  function checkOp
    "BB"
    input Operator op;
    input Integer cref_num;
    output Boolean b;
  algorithm
    b := match op
      case Operator.OPERATOR(op = NFOperator.Op.ADD)        then true;
      case Operator.OPERATOR(op = NFOperator.Op.SUB)        then true;
      case Operator.OPERATOR(op = NFOperator.Op.UMINUS)     then true;
      case Operator.OPERATOR(op = NFOperator.Op.NOT)        then true;
      case Operator.OPERATOR(op = NFOperator.Op.MUL)        then cref_num < 2;
      case Operator.OPERATOR(op = NFOperator.Op.MUL_SCALAR_ARRAY) then cref_num < 2;
      case Operator.OPERATOR(op = NFOperator.Op.MUL_ARRAY_SCALAR) then cref_num < 2;
      case Operator.OPERATOR(op = NFOperator.Op.DIV)        then cref_num < 2;
                                                            else cref_num == 0;
    end match;
  end checkOp;

  function getSimpleSets
    "extracts all simple sets from the hashTable and avoids duplicates by marking variables"
    input UnorderedMap<ComponentRef, SetPtr> map;
    output list<AliasSet> sets = {};
  protected
    UnorderedSet<ComponentRef> cref_marks = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    list<tuple<ComponentRef, SetPtr>> entry_lst;
    ComponentRef simple_cref;
    SetPtr set_ptr;
    AliasSet set;
    list<ComponentRef> simple_variables;
  algorithm
    entry_lst := UnorderedMap.toList(map);
    for entry in entry_lst loop
      (simple_cref, set_ptr) := entry;
      if not UnorderedSet.contains(simple_cref, cref_marks) then
        set := Pointer.access(set_ptr);
        sets := set :: sets;
        simple_variables := AliasSet.getSimpleVariables(set);
        for cr in simple_variables loop
          try
            UnorderedSet.addUnique(cr, cref_marks);
          else
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the set for " + ComponentRef.toString(cr) + " was already added."});
          end try;
        end for;
      end if;
    end for;
  end getSimpleSets;

  function createReplacementRules
    "Creates replacement rules from a simple set by causalizing it and replacing the expressions in order"
    input AliasSet set;
    input Pointer<Integer> index;
    input output UnorderedMap<ComponentRef, Expression> replacements;
    input Partition.Kind kind;
  protected
    Option<Pointer<Equation>> const_opt;
    list<ComponentRef> simple_variables;
    list<Pointer<Equation>> simple_equations;
  algorithm
    const_opt := AliasSet.getConstOpt(set);
    simple_variables := AliasSet.getSimpleVariables(set);
    simple_equations := AliasSet.getSimpleEquations(set);
    replacements := match const_opt
      local
        Expression rhs;
        Pointer<Equation> const_eq;
        list<Pointer<Variable>> alias_vars;
        VariablePointers vars;
        list<Pointer<Variable>> var_lst;
        EquationPointers eqs;
        list<Pointer<Equation>> eqns;
        list<StrongComponent> comps;
        AttributeCollector collector;
        Pointer<Pointer<Variable>> var_to_keep = Pointer.create(Pointer.create(NBVariable.DUMMY_VARIABLE));
        Expression res, expr;
        DifferentiationArguments args;
        array<Real> lhs;
        Integer idx_i = 1;
        list<Integer>  lst_enum;
        UnorderedMap<ComponentRef, Integer>  int_to_cref;

      case SOME(const_eq) algorithm
        // there is a constant binding -> no variable will be kept and all will be replaced by a constant
        vars := VariablePointers.fromList(list(BVariable.getVarPointer(cr, sourceInfo()) for cr in simple_variables), true);
        eqs := EquationPointers.fromList(const_eq :: simple_equations);
        // causalize the system
        (_, comps) := Causalize.simple(vars, eqs, kind);
        // create replacements from strong components
        Replacements.simple(comps, replacements);
      then replacements;

      case NONE() guard(listLength(simple_variables) == listLength(simple_equations)) algorithm
        vars := VariablePointers.fromList(list(BVariable.getVarPointer(cr, sourceInfo()) for cr in simple_variables), true);
        // solve the equation system by performing analytical-to-structural singularity conversion
        eqns := ASSC.main(simple_equations, simple_variables, index);
        eqs := EquationPointers.fromList(eqns);
        // causalize the system
        (_, comps) := Causalize.simple(vars, eqs, kind);
        // create replacements from strong components
        Replacements.simple(comps, replacements);
      then replacements;

      else algorithm
        // there is no constant binding -> all others will be replaced by one variable
        (alias_vars, collector) := chooseVariableToKeep(list(BVariable.getVarPointer(cr, sourceInfo()) for cr in simple_variables), var_to_keep);
        vars := VariablePointers.fromList(alias_vars);
        eqs := EquationPointers.fromList(simple_equations);

        // causalize the system
        (_, comps) := Causalize.simple(vars, eqs, kind);
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          print(StringUtil.headline_3("Variable to keep (values of attributes before replacements):") + BVariable.pointerToString(Pointer.access(var_to_keep))+"\n\n");
        end if;

        // create replacements from strong components
        Replacements.simple(comps, replacements);
        var_lst := VariablePointers.toList(vars);
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          print(StringUtil.headline_4("Attribute collector (before replacements): ") + collector.toString(collector) + "\n");
        end if;

        _ := resolveAliasAttributes(set, var_lst, replacements, var_to_keep, collector, index);

      then replacements;
    end match;
  end createReplacementRules;

  // function resolveSetPost (similar to above function)
  // [second case can not be called] no causalize and no create replacements
  // alias_vars instead of var_lst
  // getVariable because we use now new var_to_keep (?)

  function resolveSetPost
    "Similar to createReplacementRules but for post alias; no causalization and not creating replacements"
    input AliasSet set;
    input Pointer<Integer> index;
    input output UnorderedMap<ComponentRef, Expression> replacements;
    input Partition.Kind kind;
    output Pointer<Pointer<Variable>> var_to_keep = Pointer.create(Pointer.create(NBVariable.DUMMY_VARIABLE));
  protected
    Option<Pointer<Equation>> const_opt;
    list<ComponentRef> simple_variables;
    list<Pointer<Equation>> simple_equations;
  algorithm
    const_opt := AliasSet.getConstOpt(set);
    simple_variables := AliasSet.getSimpleVariables(set);
    simple_equations := AliasSet.getSimpleEquations(set);
    replacements := match const_opt
      local
        Pointer<Equation> const_eq;
        list<Pointer<Variable>> alias_vars;
        VariablePointers vars;
        EquationPointers eqs;
        list<StrongComponent> comps;
        AttributeCollector collector;

      case SOME(const_eq) algorithm
        // there is a constant binding -> no variable will be kept and all will be replaced by a constant
        vars := VariablePointers.fromList(list(BVariable.getVarPointer(cr, sourceInfo()) for cr in simple_variables), true);
        eqs := EquationPointers.fromList(const_eq :: simple_equations);
        // causalize the system
        (_, comps) := Causalize.simple(vars, eqs, kind);
        // create replacements from strong components
        Replacements.simple(comps, replacements);
      then replacements;

      else algorithm
        // there is no constant binding -> all others will be replaced by one variable
        (alias_vars, collector) := chooseVariableToKeep(list(BVariable.getVarPointer(cr, sourceInfo()) for cr in simple_variables), var_to_keep);

        _ := resolveAliasAttributes(set, alias_vars, replacements, var_to_keep, collector, index);

      then replacements;
    end match;
  end resolveSetPost;

  function resolveAliasAttributes
  "Resolves the attributes of aliased variables based on their replacements with respect to the variable to keep."
    input AliasSet set;
    input list<Pointer<Variable>> var_lst;
    input UnorderedMap<ComponentRef, Expression> replacements;
    input Pointer<Pointer<Variable>> var_to_keep;
    input output AttributeCollector collector;
    input Pointer<Integer> index;
  protected
    Expression rhs;
    Pointer<Equation> eq;
    Equation solved_eq;
    Status status;
  algorithm
    // solve equations for vars to have attribute conversion rules
    for var in var_lst loop
      rhs := UnorderedMap.getSafe(BVariable.getVarName(var), replacements, sourceInfo());
      eq := Equation.makeAssignment(BVariable.toExpression(var), rhs, index, NBEquation.TMP_STR, Iterator.EMPTY(), EquationAttributes.default(EquationKind.UNKNOWN, false));
      (solved_eq, status, _) := Solve.solveBody(Pointer.access(eq), BVariable.getVarName(Pointer.access(var_to_keep)), UnorderedMap.new<Function>(AbsynUtil.pathHash, AbsynUtil.pathEqual));
      if status <> NBSolve.Status.EXPLICIT then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because equation must be solved explicitly: " + Equation.toString(Pointer.access(eq))});
        fail();
      end if;
      collector := AttributeCollector.fixValues(collector, BVariable.getVarName(var), solved_eq);
    end for;

    if Flags.isSet(Flags.DEBUG_ALIAS) then
      print(StringUtil.headline_4("Attribute collector (after replacements): ") + collector.toString(collector) + "\n");
    end if;
    diffTearingSelect(collector.tearingSelect_map, set);
    stateSelectAlways(collector.stateSelect_map, set);
    checkNominalThreshold(collector.nominal_map, set);
    setNewAttributes(var_to_keep, collector, set);
    if Flags.isSet(Flags.DEBUG_ALIAS) then
      print(StringUtil.headline_3("Variable to keep (values of attributes after replacements):") + BVariable.pointerToString(Pointer.access(var_to_keep))+"\n");
    end if;
  end resolveAliasAttributes;

  function setNewAttributes
    "Sets new values for each attribute of kept variable, if possible. "
    input Pointer<Pointer<Variable>> var_to_keep_ptr;
    input AttributeCollector attrcollector;
    input AliasSet set;
  protected
    Option<ComponentRef> new_cref;
    Option<Expression> new_min, new_max, new_start;
    Binding new_nominal;
    Option<StateSelect> new_stateSelect;
    Option<TearingSelect> new_tearingSelect;
    Pointer<Variable> var_to_keep = Pointer.access(var_to_keep_ptr);
    ComponentRef keep_name;
    UnorderedMap<ComponentRef, Expression> fixed_start_map;
  algorithm
  // function calls of different set functions in NBVariable.mo
    new_min := getTightestBound(attrcollector.min_val_map, true);
    if isSome(new_min) then
      Pointer.update(var_to_keep, BVariable.setMin(Pointer.access(var_to_keep), new_min, true));
      UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_min), attrcollector.min_val_map); // update attribute collector
    end if;
    new_max := getTightestBound(attrcollector.max_val_map, false);
    if isSome(new_max) then
      Pointer.update(var_to_keep, BVariable.setMax(Pointer.access(var_to_keep), new_max, true));
      UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_max), attrcollector.max_val_map); // update attribute collector
    end if;
    new_cref := selectNominalByConfidence(attrcollector.nominal_binding_map, BVariable.getVarName(var_to_keep));
    if isSome(new_cref) then
      new_nominal := UnorderedMap.getSafe(Util.getOption(new_cref), attrcollector.nominal_binding_map, sourceInfo());
      Pointer.update(var_to_keep, BVariable.setNominal(Pointer.access(var_to_keep), new_nominal));
    end if;
    fixed_start_map := setStartFixed(attrcollector.start_map, attrcollector.fixed_map, set);
    if UnorderedMap.isEmpty(fixed_start_map) and not UnorderedMap.isEmpty(attrcollector.start_map) then
      // no fixed variable in the set: select the start value with the
      // strongest confidence as computed by the frontend (MLS 8.6.2)
      new_cref := selectStartByConfidence(attrcollector.start_map, attrcollector.start_binding_map, set);
      if isSome(new_cref) then
        new_start := SOME(UnorderedMap.getSafe(Util.getOption(new_cref), attrcollector.start_map, sourceInfo()));
        Pointer.update(var_to_keep, BVariable.setStartAttribute(Pointer.access(var_to_keep), Util.getOption(new_start), true));
        UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_start), attrcollector.start_map); // update attribute collector
      end if;
    elseif not UnorderedMap.isEmpty(fixed_start_map) then
      keep_name := BVariable.getVarName(var_to_keep);
      new_start := if UnorderedMap.contains(keep_name, fixed_start_map) then UnorderedMap.get(keep_name, fixed_start_map)
                   else SOME(listHead(UnorderedMap.valueList(fixed_start_map)));
      for cref in UnorderedMap.keyList(fixed_start_map) loop
        BVariable.setFixed(BVariable.getVarPointer(cref, sourceInfo()), false, true); // avoid having two fixed variables
        UnorderedMap.add(cref, Expression.BOOLEAN(false), attrcollector.fixed_map); // update attribute collector
      end for;
      BVariable.setFixed(var_to_keep, overwrite=true);
      UnorderedMap.add(BVariable.getVarName(var_to_keep), Expression.BOOLEAN(true), attrcollector.fixed_map); // update attribute collector
      Pointer.update(var_to_keep, BVariable.setStartAttribute(Pointer.access(var_to_keep), Util.getOption(new_start), true));
      UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_start), attrcollector.start_map); // update attribute collector
    end if;
    (new_cref, new_stateSelect) := chooseStateSelect(attrcollector.stateSelect_map);
    if isSome(new_stateSelect) and isSome(UnorderedMap.get(BVariable.getVarName(var_to_keep),attrcollector.stateSelect_map)) then // only update stateSelect value, if var_to_keep has a stateSelect value
      Pointer.update(var_to_keep, BVariable.setStateSelect(Pointer.access(var_to_keep), Util.getOption(new_stateSelect), true));
      UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_stateSelect), attrcollector.stateSelect_map); // update attribute collector
      // start value of var with StateSelect = always is stronger than start value of fixed var
      new_start := if Util.getOption(new_stateSelect) == StateSelect.ALWAYS then UnorderedMap.get(Util.getOption(new_cref), attrcollector.start_map) else NONE();
      if isSome(new_start) then
        Pointer.update(var_to_keep, BVariable.setStartAttribute(Pointer.access(var_to_keep), Util.getOption(new_start), true));
        UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_start), attrcollector.start_map); // update attribute collector
      end if;
    end if;
    new_tearingSelect := chooseTearingSelect(attrcollector.tearingSelect_map);
    if isSome(new_tearingSelect) and isSome(UnorderedMap.get(BVariable.getVarName(var_to_keep),attrcollector.tearingSelect_map)) then // only update tearingSelect value, if var_to_keep has a tearingSelect value
      Pointer.update(var_to_keep, BVariable.setTearingSelect(Pointer.access(var_to_keep), Util.getOption(new_tearingSelect), true));
      UnorderedMap.add(BVariable.getVarName(var_to_keep), Util.getOption(new_tearingSelect), attrcollector.tearingSelect_map); // update attribute collector
    end if;
    Pointer.update(var_to_keep_ptr,var_to_keep);
  end setNewAttributes;

  function chooseVariableToKeep
    "choose a variable from a list to keep. returns all variables but the one with the highest rating"
    input list<Pointer<Variable>> var_lst;
    input Pointer<Pointer<Variable>> var_to_keep = Pointer.create(Pointer.create(NBVariable.DUMMY_VARIABLE));
    output list<Pointer<Variable>> acc = {};
    output AttributeCollector attrcollector = ATTRIBUTE_COLLECTOR(
      UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<Binding>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<Binding>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<StateSelect>(ComponentRef.hash, ComponentRef.isEqual),
      UnorderedMap.new<TearingSelect>(ComponentRef.hash, ComponentRef.isEqual));
  protected
    Pointer<Variable> var;
    list<Pointer<Variable>> rest;
    Integer cur_rating, max_rating;

  algorithm
    var :: rest := var_lst;
    Pointer.update(var_to_keep, var);
    (max_rating, attrcollector) := rateVar(var, attrcollector);

    for var in rest loop
      (cur_rating, attrcollector) := rateVar(var, attrcollector);
      if cur_rating > max_rating then
        max_rating := cur_rating;
        acc := Pointer.access(var_to_keep) :: acc;
        Pointer.update(var_to_keep, var);
      else
        // do not change anything and just keep the variable and max_rating
        acc := var :: acc;
      end if;
    end for;
  end chooseVariableToKeep;

  function getTightestBound
    "Gets the largest (max = true) or smallest value of an UnorderedMap."
    input UnorderedMap<ComponentRef,Expression> map;
    input Boolean max;
    output Option<Expression> bound;
  protected
    list<Expression> constants, rest, lst_values = UnorderedMap.valueList(map);
    list<Real> values;
  algorithm
    (constants, rest) := List.splitOnTrue(lst_values, Expression.isConstNumber);
    if not listEmpty(constants) then
      values := list(Expression.realValue(val) for val in constants);
      rest := Expression.REAL(if max then List.maxElement(values, realLt) else List.minElement(values, realLt)) :: rest;
    end if;
    rest := List.uniqueOnTrue(rest, Expression.isEqual);
    if listEmpty(rest) then // constants and rest are empty
      bound := NONE();
    elseif List.hasOneElement(rest) then // one constant or one rest
      bound := SOME(listHead(rest));
    else
      bound := SOME(makeBoundCall(if max then NFBuiltinFuncs.MAX_REAL else NFBuiltinFuncs.MIN_REAL, rest));
    end if;
  end getTightestBound;

  function makeBoundCall
    "Calls the scalar min or max function, element-wise for array bounds."
    input Function fn;
    input list<Expression> args;
    output Expression exp;
  protected
    list<Expression> call_args = args;
    list<Dimension> dims = {};
    list<tuple<InstNode, Expression>> iters = {};
    InstNode iter;
    Subscript sub;
  algorithm
    for arg in args loop
      if Expression.hasArrayType(arg) then
        dims := Type.arrayDims(Expression.typeOf(arg));
        break;
      end if;
    end for;

    for dim in dims loop
      iter := InstNode.newUniqueIterator(sourceInfo());
      iters := (iter, Expression.RANGE(Type.ARRAY(Type.INTEGER(), {dim}), Expression.INTEGER(1), NONE(), Dimension.sizeExp(dim))) :: iters;
      sub := Subscript.INDEX(Expression.CREF(Type.INTEGER(), ComponentRef.makeIterator(iter, Type.INTEGER())));
      call_args := list(if Expression.hasArrayType(a) then Expression.applySubscript(sub, a) else a for a in call_args);
    end for;

    // the scalar min and max take two arguments, nest them for more
    exp :: call_args := listReverse(call_args);
    for arg in call_args loop
      exp := Expression.CALL(Call.makeTypedCall(fn, {arg, exp}, Variability.PARAMETER, NFPrefixes.Purity.PURE));
    end for;
    if not listEmpty(dims) then
      exp := Expression.CALL(Call.TYPED_ARRAY_CONSTRUCTOR(Type.liftArrayLeftList(Expression.typeOf(exp), dims),
        Variability.PARAMETER, NFPrefixes.Purity.PURE, exp, iters));
    end if;
  end makeBoundCall;

  function setStartFixed
    "Analyses start and fixed values." // case 1: 1 or 0 fixed ; case 2: more than 1 fixed
    input UnorderedMap<ComponentRef, Expression> start_map;
    input UnorderedMap<ComponentRef, Expression> fixed_map;
    input AliasSet set;
    output UnorderedMap<ComponentRef, Expression> fixed_start_map = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    list<tuple<ComponentRef, Expression>> fixed_lst = UnorderedMap.toList(fixed_map);
    list<Expression> fixed_start_lst;
    Integer count_fixed = 0;
    ComponentRef cref;
    Expression fval;
    Option<Expression> osval;
  algorithm
    for tpl in fixed_lst loop
      (cref,fval) := tpl;
      if Util.applyOptionOrDefault(Expression.uniformArrayElement(fval), Expression.isTrue, false) then
        osval := fixedStartValue(cref, start_map);
        if isSome(osval) then
          count_fixed := count_fixed + 1;
          UnorderedMap.add(cref, Util.getOption(osval), fixed_start_map);
        end if;
      end if;
    end for;
    if count_fixed > 1 then
      fixed_start_lst := UnorderedMap.valueList(fixed_start_map);
      if not List.allEqual(fixed_start_lst, Expression.isEqual) then
        // isEqual is syntactic: `true` vs. a parameter cref bound to `true` only looks different.
        // Fail only for a provable conflict (all literals), otherwise warn and pick one.
        if List.all(fixed_start_lst, Expression.isLiteral) then
          if Flags.isSet(Flags.DUMP_REPL) then
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because multiple variables are fixed with different start values!\n" + AliasSet.toString(set)
                             + "\n\tFixed start map after replacements:\n\t" + UnorderedMap.toString(fixed_start_map, ComponentRef.toString, Expression.toString,"\n\t")});
            fail();
          else
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because multiple variables are fixed with different start values! Use -d=dumprepl for more information.\n"});
            fail();
          end if;
        elseif Flags.isSet(Flags.DUMP_REPL) then
          Error.addCompilerWarning(getInstanceName() + ": Multiple variables are fixed with start values that could not be proven equal; picking one arbitrarily.\n"
                                  + AliasSet.toString(set) + "\n\tFixed start map after replacements:\n\t" + UnorderedMap.toString(fixed_start_map, ComponentRef.toString, Expression.toString,"\n\t"));
        else
          Error.addCompilerWarning(getInstanceName() + ": Multiple variables are fixed with start values that could not be proven equal; picking one arbitrarily. Use -d=dumprepl for more information.\n");
        end if;
      elseif List.allEqual(fixed_start_lst, Expression.isEqual) then
        if Flags.isSet(Flags.DUMP_REPL) then
          Error.addCompilerWarning(getInstanceName() + ": Multiple variables are fixed and have identical start values.\n"
                                  + AliasSet.toString(set) + "\n\tFixed start map after replacements:\n\t" + UnorderedMap.toString(fixed_start_map, ComponentRef.toString, Expression.toString,"\n\t"));
        else
          Error.addCompilerWarning(getInstanceName() + ": Multiple variables are fixed and have identical start values. Use -d=dumprepl for more information.\n");
        end if;
      end if;
    end if;
  end setStartFixed;

  function fixedStartValue
    "the start value of a fixed variable, the default value of its type without one.
    other types (e.g. external objects) have none."
    input ComponentRef cref;
    input UnorderedMap<ComponentRef, Expression> start_map;
    output Option<Expression> start = UnorderedMap.get(cref, start_map);
  protected
    Type ty, elem_ty;
  algorithm
    if isNone(start) then
      ty := ComponentRef.getSubscriptedType(cref);
      elem_ty := Type.arrayElementType(ty);
      if Type.isReal(elem_ty) or Type.isInteger(elem_ty) or Type.isBoolean(elem_ty) or Type.isEnumeration(elem_ty) or Type.isString(elem_ty) then
        start := SOME(Expression.makeDefaultValue(ty));
      end if;
    end if;
  end fixedStartValue;

  function selectStartByConfidence
    "Selects the start value with the strongest (lowest) confidence
     as computed by the frontend, per MLS 8.6.2. Warns if the choice
     is ambiguous (equal confidence, conflicting values)."
    input UnorderedMap<ComponentRef, Expression> start_map;
    input UnorderedMap<ComponentRef, Binding> binding_map;
    input AliasSet set;
    output Option<ComponentRef> best = NONE();
  protected
    ComponentRef cref;
    Expression val;
    Expression best_val = Expression.INTEGER(0);
    Binding b, best_b = NFBinding.EMPTY_BINDING;
    Integer cmp;
    Boolean tie = false;
  algorithm
    for tpl in UnorderedMap.toList(start_map) loop
      (cref, val) := tpl;
      b := UnorderedMap.getSafe(cref, binding_map, sourceInfo());
      cmp := if isNone(best) then -1 else Binding.compareStartConfidence(b, best_b);
      if cmp < 0 then
        (best, best_val, best_b) := (SOME(cref), val, b);
        tie := false;
      elseif cmp == 0 and not Expression.isEqual(val, best_val) then
        tie := true;
      end if;
    end for;
    if tie then
      if Flags.isSet(Flags.DUMP_REPL) then
        Error.addCompilerWarning(getInstanceName() + ": Alias set with conflicting unfixed start values of equal confidence detected.\n"
                                + AliasSet.toString(set) + "\n\tStart map after replacements:\n\t" + UnorderedMap.toString(start_map, ComponentRef.toString, Expression.toString,"\n\t"));
      else
        Error.addCompilerWarning(getInstanceName() + ": Alias set with conflicting unfixed start values of equal confidence detected. Use -d=dumprepl for more information.\n");
      end if;
    end if;
  end selectStartByConfidence;

  function selectNominalByConfidence
    "Selects the nominal value with the strongest (lowest) confidence, as
     selectStartByConfidence. NONE() if this is the value of the kept variable."
    input UnorderedMap<ComponentRef, Binding> binding_map;
    input ComponentRef kept;
    output Option<ComponentRef> best = NONE();
  protected
    ComponentRef cref;
    Binding b;
    Option<Binding> best_b = UnorderedMap.get(kept, binding_map);
  algorithm
    for tpl in UnorderedMap.toList(binding_map) loop
      (cref, b) := tpl;
      if isNone(best_b) or Binding.compareStartConfidence(b, Util.getOption(best_b)) < 0 then
        (best, best_b) := (SOME(cref), SOME(b));
      end if;
    end for;
  end selectNominalByConfidence;

  function checkNominalThreshold
    "Calculates quotient of greatest and lowest nominal value and checks if quotient is above the constant NOMINAL_THRESHOLD."
    input UnorderedMap<ComponentRef, Expression> map;
    input AliasSet set;
  protected
    list<Expression> current, lst_values = UnorderedMap.valueList(map);
    list<Option<Expression>> uniform;
    array<ExpressionIterator> arr_iter;
    ExpressionIterator iter;
    Expression exp;
    Integer index = 1;
  algorithm
    // if there are no values to compare, return
    if listEmpty(lst_values) then return; end if;

    // all expressions have to be of same size
    if not List.allEqual(list(Type.sizeOf(Expression.typeOf(e)) for e in lst_values), intEq) then
      Error.addCompilerWarning(getInstanceName() + " failed because array nominal values have different size. Use -d=dumprepl for more information.\n");
      fail();
    end if;

    uniform := list(Expression.uniformArrayElement(e) for e in lst_values);
    if List.all(uniform, isSome) then
      checkNominalThresholdSingle(list(Util.getOption(e) for e in uniform), map, set, index);
      return;
    end if;

    // array handling: create expression iterators and loop while there is a next element
    arr_iter := listArray(list(ExpressionIterator.fromExp(e) for e in lst_values));

    while ExpressionIterator.hasNext(arr_iter[1]) loop
      // get all single expressions and compare
      current := {};
      for i in 1:arrayLength(arr_iter) loop
        (iter, exp) := ExpressionIterator.next(arr_iter[i]);
        arrayUpdate(arr_iter, i, iter);
        current := exp :: current;
      end for;
      // 'current' now represents all values of one array element
      checkNominalThresholdSingle(current, map, set, index);
      index := index + 1;
    end while;
  end checkNominalThreshold;

  function checkNominalThresholdSingle
    "check the nominal of each single value"
    input list<Expression> lst_values;
    input UnorderedMap<ComponentRef, Expression> map;
    input AliasSet set;
    input Integer index;
  protected
    list<Expression> constants, rest, zeroes;
    list<Real> real_constants;
    Real nom_min, nom_max, nom_quotient;
    String str;
  algorithm
    // split by constant and non constant
    (constants, rest) := List.splitOnTrue(lst_values, Expression.isConstNumber);
    // remove and report zeros
    (zeroes, constants) := List.splitOnTrue(constants, Expression.isZero);

    // report non literal nominal values if failtrace is activated
    if Flags.isSet(Flags.FAILTRACE) and not listEmpty(rest) then
      str := getInstanceName() + ": There are non literal nominal values in following alias set:\n"
        + AliasSet.toString(set) + "\n\tNominal map after replacements (conflicting array index = "
        + intString(index) + "):\n\t" + UnorderedMap.toString(map, ComponentRef.toString, Expression.toString,"\n\t");
      Error.addCompilerWarning(str);
    end if;

    // report nominal values that are too far apart
    if not listEmpty(constants) then
      real_constants := list(abs(Expression.realValue(val)) for val in constants);
      nom_min := List.minElement(real_constants, realLt);
      nom_max := List.maxElement(real_constants, realLt);
      nom_quotient := nom_max / nom_min;
      if nom_quotient > NOMINAL_THRESHOLD then
        str := getInstanceName() + ": The quotient of the greatest and lowest nominal value is greater than the nominal threshold = "+ realString(NOMINAL_THRESHOLD) + ".";
        if Flags.isSet(Flags.DUMP_REPL) then
          str := str + "\n" + AliasSet.toString(set) + "\n\tNominal map after replacements (conflicting array index = "
            + intString(index) + "):\n\t" + UnorderedMap.toString(map, ComponentRef.toString, Expression.toString,"\n\t");
        else
          str := str + " Use -d=dumprepl for more information.\n";
        end if;
        Error.addCompilerWarning(str);
      end if;
    end if;

    // zero valued nominal values are invalid, but the models still work, so they are only reported
    if not listEmpty(zeroes) then
      str := getInstanceName() + ": Zero valued nominal values are not allowed.";
      if Flags.isSet(Flags.DUMP_REPL) then
        str := str + "\n\tNominal map after replacements (violating array index = " + intString(index) + "):\n\t"
          + UnorderedMap.toString(map, ComponentRef.toString, Expression.toString,"\n\t");
      else
        str := str + " Use -d=dumprepl for more information.\n";
      end if;
      Error.addCompilerWarning(str);
    end if;
  end checkNominalThresholdSingle;

  function stateSelectAlways
    "Throws an error if multiple variables have StateSelect = always."
    input UnorderedMap<ComponentRef, StateSelect> map;
    input AliasSet set;
  protected
    list<StateSelect> lst_values = UnorderedMap.valueList(map);
    Integer count = 0;
  algorithm
    for val in lst_values loop
      if val == StateSelect.ALWAYS then
        count := count + 1;
      end if;
    end for;
    if count > 1 then
      if Flags.isSet(Flags.DUMP_REPL) then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because multiple variables have StateSelect = always!\n" + AliasSet.toString(set)
                         + "\n\tStateSelect map after replacements:\n\t" + UnorderedMap.toString(map, ComponentRef.toString, BackendExtension.VariableAttributes.stateSelectString,"\n\t")});
        fail();
      else
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because multiple variables have StateSelect = always! Use -d=dumprepl for more information.\n"});
        fail();
      end if;
    end if;
  end stateSelectAlways;

  function diffTearingSelect
    "Shows a notification if there are different TearingSelect values."
    input UnorderedMap<ComponentRef, TearingSelect> map;
    input AliasSet set;
  protected
    list<TearingSelect> lst_values = UnorderedMap.valueList(map);
    TearingSelect first;
    list<TearingSelect> rest;
    Boolean equal = true;
  algorithm
    if not listEmpty(lst_values) then
      first :: rest := lst_values;
      for val in rest loop
        if first <> val then
          equal := false;
          break;
        end if;
      end for;
      if not equal then
        if Flags.isSet(Flags.DUMP_REPL) then
          Error.addCompilerNotification("There are different TearingSelect values.\n" + AliasSet.toString(set) + "\n\tTearingSelect map after replacements:\n\t"
                                        + UnorderedMap.toString(map, ComponentRef.toString, BackendExtension.VariableAttributes.tearingSelectString,"\n\t"));
        else
          Error.addCompilerNotification("There are different TearingSelect values. Use -d=dumprepl for more information.\n");
        end if;
      end if;
    end if;
  end diffTearingSelect;

  function chooseStateSelect
    "Chooses the StateSelect value with the highest rank among all StateSelect values."
    input UnorderedMap<ComponentRef, StateSelect> map;
    output Option<ComponentRef> chosen_cref;
    output Option<StateSelect> chosen_val;
  protected
    list<tuple<ComponentRef,StateSelect>> lst_values = UnorderedMap.toList(map);
    StateSelect sval, state_select = StateSelect.NEVER;
    ComponentRef compref, cref;
  algorithm
    if listEmpty(lst_values) then
      chosen_val := NONE();
      chosen_cref := NONE();
    elseif List.hasOneElement(lst_values) then
      (compref, sval) := listHead(lst_values);
      chosen_val := SOME(sval);
      chosen_cref := SOME(compref);
    else
      (compref, state_select) := listHead(lst_values);
      for tpl in lst_values loop
        (cref,sval) := tpl;
        if sval > state_select then
          state_select := sval;
          compref := cref;
        end if;
      end for;
      chosen_val := SOME(state_select);
      chosen_cref := SOME(compref);
    end if;
  end chooseStateSelect;

  function chooseTearingSelect
    "Chooses the TearingSelect value with the highest rank among all TearingSelect values."
    input UnorderedMap<ComponentRef, TearingSelect> map;
    output Option<TearingSelect> chosen_val;
  protected
    list<TearingSelect> lst_values = UnorderedMap.valueList(map);
    TearingSelect tearing_select;
  algorithm
    if listEmpty(lst_values) then
      chosen_val := NONE();
    elseif List.hasOneElement(lst_values) then
      chosen_val := SOME(listHead(lst_values));
    else
      tearing_select := TearingSelect.NEVER;
      for val in lst_values loop
        if val > tearing_select then
          tearing_select := val;
        end if;
      end for;
      chosen_val := SOME(tearing_select);
    end if;
  end chooseTearingSelect;

  function mean // better: geometric mean
    "Calculates the mean of values"
    input list<Expression> lst;
    output Real mean_val;
  protected
    Real cur_sum;
  algorithm
    cur_sum := sum(Expression.realValue(val) for val in lst);
    mean_val := cur_sum / listLength(lst);
    print("Mean = " + String(mean_val));
  end mean;

  function optionMinMax
    "Collects min and max attributes if available."
    input Pointer<Variable> var_ptr;
    input Option<Binding> attr_min, attr_max;
    input output AttributeCollector attrcollector;
  protected
    Binding min_b, max_b;
  algorithm
    if isSome(attr_min) then
      SOME(min_b) := attr_min;
      UnorderedMap.add(BVariable.getVarName(var_ptr), Binding.getTypedExp(min_b), attrcollector.min_val_map);
    end if;
    if isSome(attr_max) then
      SOME(max_b) := attr_max;
      UnorderedMap.add(BVariable.getVarName(var_ptr), Binding.getTypedExp(max_b), attrcollector.max_val_map);
    end if;
  end optionMinMax;

  function isAuxStart
    "true if the start value is the call of a function alias variable"
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CALL()            then true;
      case Expression.RECORD_ELEMENT()  then Expression.isCall(exp.recordExp);
      case Expression.TUPLE_ELEMENT()   then Expression.isCall(exp.tupleExp);
      // the start value of a call in a for equation with an array result
      case Expression.ARRAY()           then Array.all(exp.elements, isAuxStart);
      else false;
    end match;
  end isAuxStart;

  function optionStartFixed
    "Collects start and fixed attributes if available."
    input Pointer<Variable> var_ptr;
    input Option<Binding> attr_start, attr_fixed;
    input output AttributeCollector attrcollector;
  protected
    Binding start_b, fixed_b;
  algorithm
    if isSome(attr_start) then
      SOME(start_b) := attr_start;
      // the generated start values of function alias variables (see NBFunctionAlias) are only guesses
      if not (BVariable.isFunctionAlias(var_ptr) and Binding.source(start_b) == NFBinding.Source.GENERATED and isAuxStart(Binding.getTypedExp(start_b))) then
        UnorderedMap.add(BVariable.getVarName(var_ptr), Binding.getTypedExp(start_b), attrcollector.start_map);
        UnorderedMap.add(BVariable.getVarName(var_ptr), start_b, attrcollector.start_binding_map);
      end if;
    end if;
    if isSome(attr_fixed) then
      SOME(fixed_b) := attr_fixed;
      UnorderedMap.add(BVariable.getVarName(var_ptr), Binding.getTypedExp(fixed_b), attrcollector.fixed_map);
    end if;
  end optionStartFixed;

  function rateVar
    "Rates a variable based on attributes"
    input Pointer<Variable> var_ptr;
    output Integer rating;
    input output AttributeCollector attrcollector;
  protected
    ComponentRef name;
    Expression nominal_val;
    StateSelect stateSelect_val;
    TearingSelect tearingSelect_val;
  algorithm
    if BVariable.isFunctionAlias(var_ptr) or BVariable.isClockAlias(var_ptr) or BVariable.isAuxiliaryAlias(var_ptr) then
      rating := -10000;
    elseif isElementPlaceholder(var_ptr) then
      // keep a scalar if possible, elements can not replace other variables
      rating := -1000;
    else
      name := BVariable.getVarName(var_ptr);
      rating := -ComponentRef.depth(name);
    end if;

     () := match Pointer.access(var_ptr)
        local
          BackendExtension.VariableAttributes attr;

      case Variable.VARIABLE(backendinfo=BackendExtension.BACKEND_INFO(attributes=attr as BackendExtension.VariableAttributes.VAR_ATTR_REAL())) algorithm
        attrcollector := optionMinMax(var_ptr, attr.min, attr.max, attrcollector);
        attrcollector := optionStartFixed(var_ptr, attr.start, attr.fixed, attrcollector);
        if isSome(attr.nominal) then
          nominal_val := Binding.getTypedExp(Util.getOption(attr.nominal));
          UnorderedMap.add(BVariable.getVarName(var_ptr), nominal_val, attrcollector.nominal_map);
          UnorderedMap.add(BVariable.getVarName(var_ptr), Util.getOption(attr.nominal), attrcollector.nominal_binding_map);
        end if;
        if isSome(attr.stateSelect) then
          stateSelect_val := Util.getOption(attr.stateSelect);
          if stateSelect_val == StateSelect.ALWAYS then
            rating := rating + 100;
          elseif stateSelect_val == StateSelect.PREFER then
            rating := rating + 50;
          end if;
          UnorderedMap.add(BVariable.getVarName(var_ptr), stateSelect_val, attrcollector.stateSelect_map);
        end if;
        if isSome(attr.tearingSelect) then
          tearingSelect_val := Util.getOption(attr.tearingSelect);
          UnorderedMap.add(BVariable.getVarName(var_ptr), tearingSelect_val, attrcollector.tearingSelect_map);
        end if;
      then ();

      case Variable.VARIABLE(backendinfo=BackendExtension.BACKEND_INFO(attributes=attr as BackendExtension.VariableAttributes.VAR_ATTR_INT())) algorithm
        attrcollector := optionMinMax(var_ptr, attr.min, attr.max, attrcollector);
        attrcollector := optionStartFixed(var_ptr, attr.start, attr.fixed, attrcollector);
      then ();

      case Variable.VARIABLE(backendinfo=BackendExtension.BACKEND_INFO(attributes=attr as BackendExtension.VariableAttributes.VAR_ATTR_BOOL())) algorithm
        attrcollector := optionStartFixed(var_ptr, attr.start, attr.fixed, attrcollector);
      then ();

      else ();
    end match;
  end rateVar;

  uniontype AttributeCollector
    record ATTRIBUTE_COLLECTOR
      UnorderedMap<ComponentRef,Expression> min_val_map             "set containing all minimum values";
      UnorderedMap<ComponentRef,Expression> max_val_map             "set containing all maximum values";
      UnorderedMap<ComponentRef,Expression> start_map               "set containing all start values";
      UnorderedMap<ComponentRef,Binding> start_binding_map          "start bindings, for their confidence";
      UnorderedMap<ComponentRef,Expression> fixed_map               "set containing all fixed values";
      UnorderedMap<ComponentRef,Expression> nominal_map             "set containing all nominal values";
      UnorderedMap<ComponentRef,Binding> nominal_binding_map       "nominal bindings, for their confidence";
      UnorderedMap<ComponentRef,StateSelect> stateSelect_map        "set containing all stateSelect values";
      UnorderedMap<ComponentRef,TearingSelect> tearingSelect_map    "set containing all tearingSelect values";
    end ATTRIBUTE_COLLECTOR;

    function toString
      "Prints all sets of AttributeCollector"
      input AttributeCollector attrcollector;
      input output String str = "";
    protected
      array<UnorderedMap<ComponentRef,Expression>> array_maps;
      array<String> array_names;
    algorithm
      array_maps := listArray({attrcollector.min_val_map, attrcollector.max_val_map, attrcollector.start_map, attrcollector.fixed_map, attrcollector.nominal_map});
      array_names := listArray({"Min map", "Max map", "Start map", "Fixed map", "Nominal map"});
      for i in 1:arrayLength(array_maps) loop
        if UnorderedMap.isEmpty(array_maps[i]) == false then
          str := str + arrayGet(array_names, i) + ":\n\t"+ UnorderedMap.toString(array_maps[i], ComponentRef.toString, Expression.toString, "\n\t") + "\n";
        end if;
      end for;
      if UnorderedMap.isEmpty(attrcollector.stateSelect_map) == false then
        str := str + "StateSelect map" + ":\n\t"+ UnorderedMap.toString(attrcollector.stateSelect_map, ComponentRef.toString, BackendExtension.VariableAttributes.stateSelectString, "\n\t") + "\n";
      end if;
      if UnorderedMap.isEmpty(attrcollector.tearingSelect_map) == false then
        str := str + "TearingSelect map" + ":\n\t"+ UnorderedMap.toString(attrcollector.tearingSelect_map, ComponentRef.toString, BackendExtension.VariableAttributes.tearingSelectString, "\n\t") + "\n";
      end if;
    end toString;

    function fixValues
      "Adapts min, max and start values of each variable according to the replacements."
      input output AttributeCollector attrcollector;
      input ComponentRef var_cref;
      input Equation solved_eq;
    protected
      UnorderedMap<ComponentRef, Expression> repl = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
      Expression rhs, new_rhs, diff_rhs;
      DifferentiationArguments args;
      Boolean swap_min_max;
      Option<Expression> min_val_opt = UnorderedMap.get(var_cref, attrcollector.min_val_map);
      Option<Expression> max_val_opt = UnorderedMap.get(var_cref, attrcollector.max_val_map);
      Option<Expression> start_opt = UnorderedMap.get(var_cref, attrcollector.start_map);
      Option<Expression> nominal_opt = UnorderedMap.get(var_cref, attrcollector.nominal_map);
      Type ty;
      list<Subscript> subs;
    algorithm
      SOME(rhs) := Equation.getRHS(solved_eq);
      // min:
      if isSome(min_val_opt) then
        UnorderedMap.add(var_cref, Util.getOption(min_val_opt), repl);
        new_rhs := Expression.map(rhs, function Replacements.applySimpleExp(replacements = repl));
        new_rhs := SimplifyExp.simplify(new_rhs);
        UnorderedMap.add(var_cref, new_rhs, attrcollector.min_val_map);
        min_val_opt := UnorderedMap.get(var_cref, attrcollector.min_val_map);
      end if;

      // max:
      if isSome(max_val_opt) then
        UnorderedMap.add(var_cref, Util.getOption(max_val_opt), repl);
        new_rhs := Expression.map(rhs, function Replacements.applySimpleExp(replacements = repl));
        new_rhs := SimplifyExp.simplify(new_rhs);
        UnorderedMap.add(var_cref, new_rhs, attrcollector.max_val_map);
        max_val_opt := UnorderedMap.get(var_cref, attrcollector.max_val_map);
      end if;

      // if linear factor is negative => swap min and max. skip discontinuous and record types
      ty := Expression.typeOf(rhs);
      if (isNone(min_val_opt) and isNone(max_val_opt)) or Type.isRecord(ty) or not (Type.isContinuous(ty) or Type.isInteger(Type.elementType(ty))) then
        swap_min_max := false;
      else
        args := Differentiate.DifferentiationArguments.default(NBDifferentiate.DifferentiationType.SIMPLE);
        args.diffCref := var_cref;
        diff_rhs := rhs;
        if Type.isArray(ty) and not Type.isEmptyArray(ty) then
          // the factor is scalar (see knownArrayFactors), the first element has its sign
          subs := list(Subscript.INDEX(Expression.INTEGER(1)) for d in Type.arrayDims(ty));
          diff_rhs := Expression.applySubscripts(subs, rhs);
          if Expression.contains(diff_rhs, Expression.isSubscriptedExp) then
            diff_rhs := rhs;
          else
            args.diffCref := ComponentRef.mergeSubscripts(subs, var_cref);
          end if;
        end if;
        diff_rhs := Differentiate.differentiateExpression(diff_rhs, args);
        diff_rhs := SimplifyExp.simplify(diff_rhs);
        swap_min_max := Expression.isNegative(diff_rhs);
      end if;
      if swap_min_max then
        UnorderedMap.remove(var_cref, attrcollector.min_val_map);
        UnorderedMap.remove(var_cref, attrcollector.max_val_map);
        if isSome(max_val_opt) then
          UnorderedMap.add(var_cref, Util.getOption(max_val_opt), attrcollector.min_val_map);
        end if;
        if isSome(min_val_opt) then
          UnorderedMap.add(var_cref, Util.getOption(min_val_opt), attrcollector.max_val_map);
        end if;
      end if;

      // start:
      if isSome(start_opt) then
        UnorderedMap.add(var_cref, Util.getOption(start_opt), repl);
        new_rhs := Expression.map(rhs, function Replacements.applySimpleExp(replacements = repl));
        new_rhs := SimplifyExp.simplify(new_rhs);
        UnorderedMap.add(var_cref, new_rhs, attrcollector.start_map);
      end if;

      // nominal:
      if isSome(nominal_opt) then
        UnorderedMap.add(var_cref, Util.getOption(nominal_opt), repl);
        new_rhs := Expression.map(rhs, function Replacements.applySimpleExp(replacements = repl));
        // normalize the nominal values (remove negations)
        new_rhs := Expression.getNominal(new_rhs);
        UnorderedMap.add(var_cref, new_rhs, attrcollector.nominal_map);

        // the value for the kept variable, with the absolute value of the alias factor
        new_rhs := Expression.map(rhs, Expression.removeNegation);
        new_rhs := Expression.map(new_rhs, function Replacements.applySimpleExp(replacements = repl));
        UnorderedMap.add(var_cref, Binding.setTypedExp(SimplifyExp.simplify(new_rhs), UnorderedMap.getSafe(var_cref, attrcollector.nominal_binding_map, sourceInfo())),
          attrcollector.nominal_binding_map);
      end if;
    end fixValues;

  end AttributeCollector;

  annotation(__OpenModelica_Interface="nbackend");
end NBAlias;

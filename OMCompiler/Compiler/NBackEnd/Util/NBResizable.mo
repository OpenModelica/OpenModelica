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

encapsulated uniontype NBResizable
" file:         NBResizable.mo
  package:      NBResizable
  description:  This file contains util functions for resizable parameters.
"

protected
  // frontend imports
  import NFBackendExtension.{BackendInfo, VariableAttributes, VariableKind};
  import Binding = NFBinding;
  import Call = NFCall;
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import SimplifyExp = NFSimplifyExp;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Operator = NFOperator;
  import Variable = NFVariable;

  // backend imports
  import NFInstNode.InstNode;
  import NBEquation.{Equation, Iterator, EquationPointers, EquationAttributes, EquationKind};
  import NBVariable.{VarData, VariablePointers};
  import BVariable = NBVariable;
  import Differentiate = NBDifferentiate;
  import NBDifferentiate.DifferentiationArguments;
  import Replacements = NBReplacements;
  import Solve = NBSolve;
  import Array;
  import ErrorExt;
public
  constant Boolean debug = false; // SET TO TRUE FOR DEBUGGING
  type EvalOrder = enumeration(INDEPENDENT, FORWARD, BACKWARD, FAILED);

  function resize
    "this resizes the resizable parameters to the optimal value to get the smallest possible system"
    input output EquationPointers equations;
    input output VarData varData;
  protected
    UnorderedSet<ComponentRef> parameters, min_parameters;
    UnorderedMap<ComponentRef, Expression> optimal_values;
    // c2p: constraint to parameters map
    // p2c: parameter to constraints map
    // i: inequality constraints
    // e: equality constraints
    UnorderedMap<Expression, ParameterList> c2pi, c2pe;
    UnorderedMap<ComponentRef, ConstraintList> p2ci, p2ce;
    UnorderedMap<ComponentRef, String> fixed;
    UnorderedMap<ComponentRef, Expression> real_values;
    UnorderedMap<ComponentRef, Integer> bounds;
    ComponentRef cref;
    Integer bound;
    VariablePointers variables;
  algorithm
    varData := match varData
      // only do something if there are resizable variables
      case VarData.VAR_DATA_SIM() guard(VariablePointers.size(varData.resizables) > 0) algorithm
        // prepare sets and maps
        parameters        := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        min_parameters    := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        optimal_values    := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
        c2pi              := UnorderedMap.new<ParameterList>(Expression.hash, Expression.isEqual);
        c2pe              := UnorderedMap.new<ParameterList>(Expression.hash, Expression.isEqual);

        // parameters that change the structure of the model keep their value
        real_values := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
        (fixed, bounds) := checkStructure(equations, varData.variables, real_values);
        if not UnorderedMap.isEmpty(fixed) then
          (equations, variables) := fixParameters(fixed, real_values, equations, varData.variables);
          varData.variables := variables;
        end if;

        // find the optimal values for iterators
        EquationPointers.map(equations, function findOptimalResizableValues(parameters = parameters, min_parameters = min_parameters, optimal_values = optimal_values, c2pi = c2pi, c2pe = c2pe));

        // 0 >= H + T - p, see checkStructure
        for tpl in UnorderedMap.toList(bounds) loop
          (cref, bound) := tpl;
          UnorderedSet.add(cref, parameters);
          UnorderedMap.add(Expression.MULTARY({Expression.INTEGER(bound)}, {Expression.fromCref(cref)}, Operator.makeAdd(Type.INTEGER())), {cref}, c2pi);
        end for;

        // constraints of single elements also contain parameters that no iterator depends on
        for params in listAppend(UnorderedMap.valueList(c2pi), UnorderedMap.valueList(c2pe)) loop
          for p in params loop
            UnorderedSet.add(p, parameters);
          end for;
        end for;

        // initialize the optimal values for parameters with their min or max attribute (or 0 if none available)
        parameters := UnorderedSet.selfMap(parameters, function setInitialValues(min_parameters = min_parameters, optimal_values = optimal_values));

        if debug then
          print(optimalValuesToString(optimal_values, StringUtil.headline_2("[debug] Initial Resizable Parameter Values:") + "\n"));
          print(StringUtil.headline_2("[debug] Final Inequality Constraints:"));
          if UnorderedMap.isEmpty(c2pi) then
            print("  <No Constraints>\n\n");
          else
            print(List.toStringCustom(UnorderedMap.keyList(c2pi), Expression.toString, "", "  0 >= ", "\n  0 >= ", "\n") + "\n");
          end if;
          print(StringUtil.headline_2("[debug] Final Equality Constraints:"));
          if UnorderedMap.isEmpty(c2pe) then
            print("  <No Constraints>\n\n");
          else
            print(List.toStringCustom(UnorderedMap.keyList(c2pe), Expression.toString, "", "  0 = ", "\n  0 = ", "\n") + "\n");
          end if;
        end if;

        // compute the optimal values by checking constraints
        p2ci := invertConstraintParameterMap(c2pi, parameters);
        p2ce := invertConstraintParameterMap(c2pe, parameters);
        computeOptimalValues(optimal_values, c2pi, p2ci, c2pe, p2ce);

        // traverse the model and update all values depending on these resizable parameters
        (equations, variables) := applyToTypes(function Type.applyToDims(func = function updateDimension(optimal_values = optimal_values)), equations, varData.variables);
        varData.variables := VariablePointers.mapPtr(variables, function BVariable.updateResizableParameter(optimal_values = optimal_values));

        if Flags.isSet(Flags.DUMP_RESIZABLE) or debug then
          print(optimalValuesToString(optimal_values));
        end if;
        // the model has to be balanced for the analysis size as for the actual size
        if not balanceKept(equations, varData.unknowns) then
          fixed := UnorderedMap.new<String>(ComponentRef.hash, ComponentRef.isEqual);
          for p in UnorderedSet.toList(parameters) loop
            if BVariable.checkCref(p, BVariable.isResizableParameter, sourceInfo()) then
              UnorderedMap.add(p, "the model is not balanced for the size " + Expression.toString(UnorderedMap.getOrFail(p, optimal_values)) + ".", fixed);
            end if;
          end for;
          (equations, variables) := fixParameters(fixed, real_values, equations, varData.variables);
          varData.variables := variables;
        end if;

        varData.resizable := List.any(VariablePointers.toList(varData.resizables), BVariable.isResizableParameter);
      then varData;

      else algorithm
        if Flags.isSet(Flags.DUMP_RESIZABLE) or debug then
          print(StringUtil.headline_2("[dumpResizable] No resizable parameters were detected in the model."));
        end if;
      then varData;
    end match;
  end resize;

  function detect
    "this function detects if an equation is resizable"
    input Equation eqn;
    input ComponentRef cref_to_solve;
    output UnorderedMap<ComponentRef, EvalOrder> order = UnorderedMap.new<EvalOrder>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    Pointer<Variable> var_ptr = BVariable.getVarPointer(cref_to_solve, sourceInfo());
    UnorderedSet<ComponentRef> var_occurences = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedSet<ComponentRef> ite_occurences;
    list<ComponentRef> occ_lst, iterators;
    list<list<Subscript>> subs;
    list<Subscript> subs_to_solve, local_subs;
    Subscript sub_to_solve;
    ComponentRef iter;
    DifferentiationArguments args;
    Option<Integer> opt_factor;
    Integer factor;
    Integer shift_value, v2;
    EvalOrder eval;
    Boolean stop;
    Integer n;
  algorithm
    order := match eqn
      case Equation.FOR_EQUATION() algorithm
        for body in eqn.body loop
          Equation.map(body, function collectVars(func = function isVarOrRecordOf(var_ptr = var_ptr), collector = var_occurences));
          occ_lst := UnorderedSet.toList(var_occurences);
          (iterators, _)  := Iterator.getFrames(Equation.getForIterator(eqn));
          order := UnorderedMap.fromLists(iterators, list(EvalOrder.INDEPENDENT for i in iterators), ComponentRef.hash, ComponentRef.isEqual);
          if listLength(occ_lst) > 1 then
            subs  := list(ComponentRef.subscriptsAllWithWholeFlat(cref) for cref in occ_lst);
            subs_to_solve := ComponentRef.subscriptsAllWithWholeFlat(cref_to_solve);
            // a record has the outer subscripts of its fields
            n := min(listLength(l) for l in subs_to_solve :: subs);
            subs  := List.transposeList(list(List.firstN(l, n) for l in subs));
            subs_to_solve := List.firstN(subs_to_solve, n);
            stop := false;
            for dim in List.zip(subs, subs_to_solve) loop
              (local_subs, sub_to_solve) := dim;
              ite_occurences := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
              for sub in local_subs loop
                Subscript.mapExp(sub, function collectVars(func = BVariable.isIterator, collector = ite_occurences));
              end for;
              iterators := UnorderedSet.toList(ite_occurences);
              () := match iterators
                // literal subscripts in this dimension do not restrict the order
                case {} then ();

                case {iter} algorithm
                  eval := UnorderedMap.getSafe(iter, order, sourceInfo());
                  if eval < EvalOrder.FAILED then
                    args := DifferentiationArguments.simpleCref(iter);
                    opt_factor := NONE();
                    for sub in local_subs loop
                      factor := getFactor(Subscript.toExp(sub), args, opt_factor);
                      opt_factor := SOME(factor);
                    end for;

                    () := match opt_factor
                      case SOME(factor) guard(factor <> 0) algorithm
                        try
                          Expression.INTEGER(shift_value) := getShift(Subscript.toExp(sub_to_solve), iter);
                          for sub in local_subs loop
                            Expression.INTEGER(v2) := getShift(Subscript.toExp(sub), iter);
                            eval := match eval
                              case EvalOrder.INDEPENDENT  guard(shift_value == v2)  then EvalOrder.INDEPENDENT;
                              case EvalOrder.INDEPENDENT  guard(shift_value > v2)   then EvalOrder.FORWARD;
                              case EvalOrder.INDEPENDENT  guard(shift_value < v2)   then EvalOrder.BACKWARD;
                              case EvalOrder.FORWARD      guard(shift_value >= v2)  then EvalOrder.FORWARD;
                              case EvalOrder.BACKWARD     guard(shift_value <= v2)  then EvalOrder.BACKWARD;
                              else EvalOrder.FAILED;
                            end match;
                          end for;
                          if eval == EvalOrder.FAILED then break; end if;
                        else
                          eval := EvalOrder.FAILED;
                        end try;
                        UnorderedMap.add(iter, eval, order);
                      then ();
                      else ();
                    end match;
                  end if;
                then ();

                else algorithm
                  for it in iterators loop
                    UnorderedMap.add(it, EvalOrder.FAILED, order);
                  end for;
                  stop := true;
                then ();
              end match;
              if stop then break; end if;
            end for;
          end if;
        end for;
      then order;
      else algorithm
        order := UnorderedMap.fromLists({ComponentRef.EMPTY()}, {EvalOrder.FAILED}, ComponentRef.hash, ComponentRef.isEqual);
      then order;
    end match;
  end detect;

  function addDimensionParameters
    "A dimension of a resizable array that is an expression of parameters (N-1,
    nT+1) gets an Integer parameter $DIM_k with the expression as start value.
    The init file refers to it by value reference like to a plain size parameter,
    and the generated function updateStructuralParameters computes it from the
    start values of the other parameters (possibly changed with -override) before
    the runtime allocates the arrays."
    input output VarData varData;
  protected
    list<Expression> dim_exps = {};
    list<Pointer<Variable>> dim_params = {};
    Pointer<Variable> var_ptr;
    Variable var;
    ComponentRef cref;
    Integer idx = 1;
  algorithm
    varData := match varData
      case VarData.VAR_DATA_SIM() algorithm
        // all lists: e.g. the function alias variables of the initialization are not in variables
        for v in List.flatten(list(VariablePointers.toList(l) for l in {varData.variables, varData.unknowns,
            varData.knowns, varData.initials, varData.auxiliaries, varData.aliasVars, varData.nonTrivialAlias})) loop
          // calculated size parameters (s.N = N) have no start value at runtime
          Pointer.update(v, Variable.applyToType(Pointer.access(v), function Type.applyToDims(func = resolveSizeParameters)));
          for dim in Type.arrayDims(Variable.typeOf(Pointer.access(v))) loop
            dim_exps := match dim
              case Dimension.RESIZABLE() guard isDimensionExpression(dim.exp) and not List.isMemberOnTrue(dim.exp, dim_exps, Expression.isEqual)
                then dim.exp :: dim_exps;
              case Dimension.EXP() guard isDimensionExpression(dim.exp) and not List.isMemberOnTrue(dim.exp, dim_exps, Expression.isEqual)
                then dim.exp :: dim_exps;
              else dim_exps;
            end match;
          end for;
        end for;
        for e in listReverse(dim_exps) loop
          (var_ptr, cref) := BVariable.makeAuxVar("$DIM", idx, Type.INTEGER(), true);
          var := BVariable.setStartAttribute(Pointer.access(var_ptr), e, true);
          Pointer.update(var_ptr, var);
          dim_params := var_ptr :: dim_params;
          idx := idx + 1;
        end for;
        if not listEmpty(dim_params) then
          dim_params := listReverse(dim_params);
          varData.variables := VariablePointers.addList(dim_params, varData.variables);
          varData.knowns := VariablePointers.addList(dim_params, varData.knowns);
          varData.resizables := VariablePointers.addList(dim_params, varData.resizables);
        end if;
      then varData;
      else varData;
    end match;
  end addDimensionParameters;

  function resolveSizeParameters
    "replaces Integer parameters with a non-literal binding in a resizable
    dimension by their binding, e.g. s.N with binding N"
    input output Dimension dim;
  algorithm
    dim := match dim
      case Dimension.RESIZABLE() algorithm
        dim.exp := Expression.map(dim.exp, resolveSizeParameter);
      then dim;
      else dim;
    end match;
  end resolveSizeParameters;

  function resolveSizeParameter
    "the parameter also gets the resolved binding as start value, so that
    updateStructuralParameters computes it before systems are sized by it"
    input output Expression exp;
  protected
    Pointer<Variable> var_ptr;
    Variable var;
  algorithm
    exp := match exp
      case Expression.CREF(ty = Type.INTEGER()) guard InstNode.isVar(ComponentRef.node(exp.cref)) algorithm
        var_ptr := BVariable.getVarPointer(exp.cref, sourceInfo());
        var := Pointer.access(var_ptr);
      then match Binding.getExpOpt(var.binding)
        local
          Expression b;
        case SOME(b) guard BVariable.isParamOrConst(var_ptr) and not Expression.isLiteral(b) algorithm
          b := Expression.map(b, resolveSizeParameter);
          Pointer.update(var_ptr, BVariable.setStartAttribute(var, b, true));
        then b;
        else exp;
      end match;
      else exp;
    end match;
  end resolveSizeParameter;

  function isDimensionExpression
    "true for a dimension that is neither a literal nor a plain parameter"
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.INTEGER() then false;
      case Expression.CREF() then false;
      else not Expression.isLiteral(exp);
    end match;
  end isDimensionExpression;

  function orderFailed
    input EvalOrder eo;
    output Boolean b = eo == EvalOrder.FAILED;
  end orderFailed;

  function orderString
    input EvalOrder eo;
    output String str;
  algorithm
    str := match eo
      case EvalOrder.INDEPENDENT then "INDEPENDENT";
      case EvalOrder.FORWARD then "FORWARD";
      case EvalOrder.BACKWARD then "BACKWARD";
      else "FAILED";
    end match;
  end orderString;

protected
  type ParameterList = list<ComponentRef>;
  type ConstraintList = list<Expression>;
  type Occurences = UnorderedSet<Expression>;

  uniontype Separation
    "the elements of a resizable dimension that are addressed from the start
    (head H) or from the end (tail T), and the period P of the iterator shifts"
    record SEPARATION
      Integer head;
      Integer tail;
      Option<Integer> firstShift;
      Integer period "gcd of the differences of the iterator shifts, 0 if there are none";
    end SEPARATION;

    function addHead
      input output Separation sep;
      input Integer n;
    algorithm
      sep.head := intMax(sep.head, n);
    end addHead;

    function addTail
      input output Separation sep;
      input Integer n;
    algorithm
      sep.tail := intMax(sep.tail, n);
    end addTail;

    function addShift
      input output Separation sep;
      input Integer shift;
    algorithm
      sep := match sep.firstShift
        local
          Integer first;
        case SOME(first) algorithm
          sep.period := Util.gcd(sep.period, intAbs(shift - first));
        then sep;
        else algorithm
          sep.firstShift := SOME(shift);
        then sep;
      end match;
    end addShift;

    function merge
      "combines the separations of two equations"
      input Separation sep1;
      input Separation sep2;
      output Separation sep = SEPARATION(intMax(sep1.head, sep2.head), intMax(sep1.tail, sep2.tail),
        NONE(), Util.gcd(sep1.period, sep2.period));
    end merge;
  end Separation;

  constant Separation EMPTY_SEPARATION = Separation.SEPARATION(0, 0, NONE(), 0);
  constant tuple<ComponentRef, Expression> END_TPL = (ComponentRef.EMPTY(), Expression.END());

  function checkStructure
    "finds the resizable parameters that change the structure of the model and
    returns the lower bound p >= H + T for the others, see collectSeparation"
    input EquationPointers equations;
    input VariablePointers variables;
    input UnorderedMap<ComponentRef, Expression> real_values;
    output UnorderedMap<ComponentRef, String> fixed = UnorderedMap.new<String>(ComponentRef.hash, ComponentRef.isEqual);
    output UnorderedMap<ComponentRef, Integer> bounds = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    UnorderedMap<ComponentRef, Separation> seps = UnorderedMap.new<Separation>(ComponentRef.hash, ComponentRef.isEqual);
    ComponentRef p;
    Separation sep;
    Integer bound;
  algorithm
    VariablePointers.map(variables, function checkAdmissibleDimensions(fixed = fixed));
    EquationPointers.map(equations, function checkAdmissibleEquation(fixed = fixed));
    EquationPointers.map(equations, function collectSeparation(seps = seps));
    for tpl in UnorderedMap.toList(seps) loop
      (p, sep) := tpl;
      bound := sep.head + sep.tail;
      if UnorderedMap.contains(p, fixed) then
        // already fixed for another reason
      elseif sep.period > 1 then
        addFixed({p}, "the structure of the model can depend on the remainder of the division by " + intString(sep.period) + ".", fixed);
      elseif parameterValue(p, real_values) < bound then
        addFixed({p}, "the structure of the model is the same for all sizes from " + intString(bound) + " on.", fixed);
      else
        UnorderedMap.add(p, bound, bounds);
      end if;
    end for;
  end checkStructure;

  function checkAdmissibleDimensions
    "fixes the parameters of resizable dimensions that are not of the form p + c"
    input output Variable var;
    input UnorderedMap<ComponentRef, String> fixed;
  algorithm
    for dim in Type.arrayDims(var.ty) loop
      () := match dim
        case Dimension.RESIZABLE() guard(not isAdmissibleForm(dim.exp)) algorithm
          addFixed(resizableParameters(dim.exp), "the dimension " + Expression.toString(dim.exp) + " of " + ComponentRef.toString(var.name) + " is not of the form p + c.", fixed);
        then ();
        else ();
      end match;
    end for;
  end checkAdmissibleDimensions;

  function checkAdmissibleEquation
    "fixes the resizable parameters of an equation whose structure is not the
    same for all sizes. Subscripts, range bounds and relations with iterators
    have to be affine (see affineForm) with an iterator coefficient of -1, 0 or
    1, e.g. c, i + c, c - i, p + c or p - i + c, or cyclic (see isCyclicForm),
    with literals c, iterators i and resizable parameters p."
    input output Equation eqn;
    input UnorderedMap<ComponentRef, String> fixed;
  protected
    UnorderedSet<ComponentRef> params = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    Pointer<Boolean> ok;
  algorithm
    Equation.map(eqn, function collectResizables(collector = params));
    if not UnorderedSet.isEmpty(params) then
      ok := Pointer.create(true);
      Equation.map(eqn, function checkAdmissibleExp(ok = ok));
      if not Pointer.access(ok) then
        addFixed(UnorderedSet.toList(params), "the structure of the model depends on it in the equation:\n" + Equation.toString(eqn), fixed);
      end if;
    end if;
  end checkAdmissibleEquation;

  function checkAdmissibleExp
    "needs to be mapped with Expression.map()"
    input output Expression exp;
    input Pointer<Boolean> ok;
  algorithm
    if Pointer.access(ok) then
      () := match exp
        case Expression.CREF() guard(not isSymbol(exp.cref)) algorithm
          for sub in ComponentRef.subscriptsAllFlat(exp.cref) loop
            if not isAdmissibleSubscript(sub) then
              Pointer.update(ok, false);
            end if;
          end for;
        then ();
        case Expression.RANGE() guard(not isAdmissibleRange(exp)) algorithm
          Pointer.update(ok, false);
        then ();
        case Expression.RELATION() guard((containsSymbol(exp.exp1) or containsSymbol(exp.exp2))
            and not (isAdmissibleForm(exp.exp1) and isAdmissibleForm(exp.exp2))) algorithm
          Pointer.update(ok, false);
        then ();
        else ();
      end match;
    end if;
  end checkAdmissibleExp;

  function isAdmissibleSubscript
    input Subscript sub;
    output Boolean b;
  algorithm
    b := match sub
      case Subscript.INDEX() then not Expression.contains(sub.index, isSymbolExp) or isAdmissibleForm(sub.index) or isCyclicForm(sub.index);
      case Subscript.SLICE(slice = Expression.RANGE()) then isAdmissibleRange(sub.slice);
      case Subscript.SLICE() then not Expression.contains(sub.slice, isSymbolExp);
      case Subscript.WHOLE() then true;
      else not Expression.contains(Subscript.toExp(sub), isSymbolExp);
    end match;
  end isAdmissibleSubscript;

  function isAdmissibleRange
    input Expression range;
    output Boolean b;
  algorithm
    b := match range
      case Expression.RANGE() guard(Expression.contains(range, isSymbolExp)) then
        Expression.isLiteral(Util.getOptionOrDefault(range.step, Expression.INTEGER(1)))
        and isAdmissibleForm(range.start) and isAdmissibleForm(range.stop);
      else true;
    end match;
  end isAdmissibleRange;

  function isCyclicForm
    "true if exp is c + mod(i + d, p) with literals c, d, an iterator i and a
    resizable parameter p. Such subscripts close a ring of p elements."
    input Expression exp;
    output Boolean b;
  protected
    list<Expression> mods;
    Expression mod_call, arg, modulus, rest;
    Boolean ok;
    Integer coef;
    list<ComponentRef> params;
  algorithm
    mods := Expression.fold(exp, collectModCalls, {});
    b := match mods
      case {mod_call as Expression.CALL()} algorithm
        {arg, modulus} := Call.arguments(mod_call.call);
        (ok, _, coef, _, params) := affineForm(arg);
        ok := ok and (coef == 1 or coef == -1) and listEmpty(params);
        (b, _, coef, _, params) := affineForm(modulus);
        ok := ok and b and coef == 0 and List.hasOneElement(params);
        rest := SimplifyExp.simplify(Replacements.single(exp, mod_call, Expression.INTEGER(0)));
      then ok and Expression.isInteger(rest);
      else false;
    end match;
  end isCyclicForm;

  function collectModCalls
    input Expression exp;
    input output list<Expression> mods;
  algorithm
    mods := match exp
      case Expression.CALL() guard(Call.isNamed(exp.call, "mod")) then exp :: mods;
      else mods;
    end match;
  end collectModCalls;

  function isAdmissibleForm
    input Expression exp;
    output Boolean b;
  algorithm
    (b, _, _, _, _) := affineForm(exp);
  end isAdmissibleForm;

  function affineForm
    "checks if exp is c + a*i + p_1 + ... + p_n with a literal c, a in {-1, 0, 1},
    an iterator i and resizable parameters p_k. The coefficients are computed by
    evaluation and checked at two more points to reject e.g. mod(i, 3) + 1."
    input Expression exp;
    output Boolean b;
    output Integer shift = 0;
    output Integer iter_coef = 0;
    output Option<ComponentRef> iter = NONE();
    output list<ComponentRef> params = {};
  protected
    UnorderedSet<ComponentRef> sym_set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    list<ComponentRef> syms;
    list<Integer> coefs = {}, point;
    Integer coef, k;
  algorithm
    if not Expression.fold(exp, function collectSymbolsFold(syms = sym_set), true) then
      b := false; return;
    end if;
    syms := UnorderedSet.toList(sym_set);
    try
      SOME(shift) := evaluateAt(exp, syms, list(0 for s in syms));
      for s in syms loop
        SOME(coef) := evaluateAt(exp, {s}, {1});
        coef := coef - shift;
        if ComponentRef.isIterator(s) then
          if coef < -1 or coef > 1 or (coef <> 0 and isSome(iter)) then fail(); end if;
          if coef <> 0 then
            iter := SOME(s);
            iter_coef := coef;
          end if;
        elseif coef == 1 then
          params := s :: params;
        else
          fail();
        end if;
        coefs := coef :: coefs;
      end for;
      coefs := listReverse(coefs);
      for base in {1009, 2003} loop
        point := list(base + 37*i for i in 1:listLength(syms));
        SOME(k) := evaluateAt(exp, syms, point);
        if k <> shift + sum(c*v threaded for c in coefs, v in point) then fail(); end if;
      end for;
      b := true;
    else
      b := false;
    end try;
  end affineForm;

  function collectSeparation
    "collects the separation of every resizable parameter p, see Separation.
    For P <= 1 and p >= H + T head and tail do not overlap, so the structure
    repeats for larger sizes."
    input output Equation eqn;
    input UnorderedMap<ComponentRef, Separation> seps;
  protected
    UnorderedMap<ComponentRef, Expression> frames = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, Separation> local_seps = UnorderedMap.new<Separation>(ComponentRef.hash, ComponentRef.isEqual);
    list<ComponentRef> names;
    list<Expression> ranges;
    ComponentRef p;
    Separation sep;
  algorithm
    () := match eqn
      case Equation.FOR_EQUATION() algorithm
        (names, ranges) := Iterator.getFrames(eqn.iter);
        for tpl in List.zip(names, ranges) loop
          UnorderedMap.add(Util.tuple21(tpl), Util.tuple22(tpl), frames);
        end for;
      then ();
      else ();
    end match;
    // the iterator shifts are compared within one equation
    Equation.map(eqn, function collectSeparationExp(frames = frames, seps = local_seps));
    for tpl in UnorderedMap.toList(local_seps) loop
      (p, sep) := tpl;
      UnorderedMap.add(p, Separation.merge(sep, UnorderedMap.getOrDefault(p, seps, EMPTY_SEPARATION)), seps);
    end for;
  end collectSeparation;

  function collectSeparationExp
    "needs to be mapped with Expression.map()"
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> frames;
    input UnorderedMap<ComponentRef, Separation> seps;
  protected
    Variable var;
    Dimension dim;
    Subscript sub;
  algorithm
    () := match exp
      case Expression.CREF() guard(not isSymbol(exp.cref) and InstNode.isVar(ComponentRef.node(exp.cref))) algorithm
        var := Pointer.access(BVariable.getVarPointer(exp.cref, sourceInfo()));
        for tpl in List.zip(Type.arrayDims(var.ty), ComponentRef.subscriptsAllWithWholeFlat(exp.cref)) loop
          (dim, sub) := tpl;
          () := match (dim, sub)
            case (Dimension.RESIZABLE(), Subscript.INDEX()) algorithm
              addSubscriptSeparation(dim.exp, sub.index, frames, seps);
            then ();
            else ();
          end match;
        end for;
      then ();
      else ();
    end match;
  end collectSeparationExp;

  function addSubscriptSeparation
    "updates the separation of the parameter p of a dimension p + c with an index"
    input Expression dimExp;
    input Expression index;
    input UnorderedMap<ComponentRef, Expression> frames;
    input UnorderedMap<ComponentRef, Separation> seps;
  protected
    Boolean ok;
    Integer shift, coef;
    Option<ComponentRef> iter;
    list<ComponentRef> params;
    ComponentRef p;
    Separation sep;
  algorithm
    (ok, _, _, _, params) := affineForm(dimExp);
    if not (ok and List.hasOneElement(params)) then
      return;
    end if;
    p := listHead(params);
    sep := UnorderedMap.getOrDefault(p, seps, EMPTY_SEPARATION);
    (ok, shift, coef, iter, params) := affineForm(index);
    if ok then
      sep := match (iter, params)
        // x[c] and x[p + c]
        case (NONE(), {}) then Separation.addHead(sep, shift);
        case (NONE(), {_}) then Separation.addTail(sep, 1 - shift);
        // x[i + c], x[c - i] or x[p - i + c]
        case (SOME(_), _) guard(UnorderedMap.contains(Util.getOption(iter), frames))
          then iteratorSeparation(sep, shift, coef, listLength(params), UnorderedMap.getOrFail(Util.getOption(iter), frames));
        else sep;
      end match;
    end if;
    UnorderedMap.add(p, sep, seps);
  end addSubscriptSeparation;

  function iteratorSeparation
    "updates the separation with an index n*p + shift + coef*i for the range of
    i. The elements at the bounds of the range are head or tail elements if the
    bound is fixed relative to the start (n = 0) or to the end (n = 1)."
    input output Separation sep;
    input Integer shift;
    input Integer coef;
    input Integer numParams "n of the index";
    input Expression range;
  protected
    Boolean ok;
    Integer c, n, index;
    list<ComponentRef> params;
  algorithm
    sep := match range
      case Expression.RANGE() guard(isNone(range.step)) algorithm
        for lower in {true, false} loop
          // the bound of i that gives the lowest or highest index
          (ok, c, _, _, params) := affineForm(if lower == (coef == 1) then range.start else range.stop);
          n := numParams + coef*listLength(params);
          index := shift + coef*c;
          if ok and n == 0 then
            sep := Separation.addHead(sep, if lower then index - 1 else index);
          elseif ok and n == 1 then
            sep := Separation.addTail(sep, if lower then 1 - index else -index);
          end if;
        end for;
        if coef == 1 and numParams == 0 then
          sep := Separation.addShift(sep, shift);
        end if;
      then sep;
      else sep;
    end match;
  end iteratorSeparation;

  function evaluateAt
    input Expression exp;
    input list<ComponentRef> syms;
    input list<Integer> values "other symbols are 0";
    output Option<Integer> res;
  protected
    UnorderedSet<ComponentRef> all = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, Expression> repl = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    Expression e;
  algorithm
    Expression.fold(exp, function collectSymbolsFold(syms = all), true);
    for s in UnorderedSet.toList(all) loop
      UnorderedMap.add(s, Expression.INTEGER(0), repl);
    end for;
    for tpl in List.zip(syms, values) loop
      UnorderedMap.add(Util.tuple21(tpl), Expression.INTEGER(Util.tuple22(tpl)), repl);
    end for;
    e := Expression.map(exp, function Replacements.applySimpleExp(replacements = repl));
    e := SimplifyExp.simplify(e);
    res := match e
      case Expression.INTEGER() then SOME(e.value);
      else NONE();
    end match;
  end evaluateAt;

  function isSymbol
    "iterators and resizable parameters"
    input ComponentRef cref;
    output Boolean b = ComponentRef.isIterator(cref) or BVariable.checkCref(cref, BVariable.isResizableParameter, sourceInfo());
  end isSymbol;

  function isSymbolExp
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then isSymbol(exp.cref);
      else false;
    end match;
  end isSymbolExp;

  function containsSymbol
    "true if exp contains a symbol outside of the subscripts of variables"
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then isSymbol(exp.cref);
      else Expression.containsShallow(exp, containsSymbol);
    end match;
  end containsSymbol;

  function collectSymbolsFold
    "needs to be mapped with Expression.fold(). False if a variable occurs."
    input Expression exp;
    input UnorderedSet<ComponentRef> syms;
    input output Boolean b;
  algorithm
    () := match exp
      case Expression.CREF() guard(isSymbol(exp.cref)) algorithm
        UnorderedSet.add(exp.cref, syms);
      then ();
      case Expression.CREF() algorithm
        b := false;
      then ();
      else ();
    end match;
  end collectSymbolsFold;

  function addFixed
    "the first reason for a parameter is kept"
    input list<ComponentRef> params;
    input String reason;
    input UnorderedMap<ComponentRef, String> fixed;
  algorithm
    for p in params loop
      UnorderedMap.tryAdd(p, reason, fixed);
    end for;
  end addFixed;

  function resizableParameters
    input Expression exp;
    output list<ComponentRef> params;
  protected
    UnorderedSet<ComponentRef> set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    Expression.map(exp, function collectResizables(collector = set));
    params := UnorderedSet.toList(set);
  end resizableParameters;

  function fixParameters
    "replaces the fixed parameters by their values and makes the dimensions that
    only depend on them literal"
    input UnorderedMap<ComponentRef, String> fixed;
    input UnorderedMap<ComponentRef, Expression> real_values;
    input output EquationPointers equations;
    input output VariablePointers variables;
  protected
    UnorderedMap<ComponentRef, Expression> values = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    ComponentRef cref;
    Expression value;
    Pointer<Variable> var_ptr;
    Variable var;
  algorithm
    for p in UnorderedMap.keyList(fixed) loop
      UnorderedMap.add(p, Expression.INTEGER(parameterValue(p, real_values)), values);
    end for;

    for tpl in UnorderedMap.toList(values) loop
      (cref, value) := tpl;
      var_ptr := BVariable.getVarPointer(cref, sourceInfo());
      var := Pointer.access(var_ptr);
      var.backendinfo := BackendInfo.setFixedSize(var.backendinfo);
      var.backendinfo := BackendInfo.setVarKind(var.backendinfo, VariableKind.PARAMETER(NONE()));
      Pointer.update(var_ptr, var);
      Error.addCompilerWarning("The resizable parameter " + ComponentRef.toString(var.name) + " keeps its value "
        + Expression.toString(value) + ", because " + UnorderedMap.getSafe(cref, fixed, sourceInfo()));
    end for;

    (equations, variables) := applyToTypes(function Type.applyToDims(func = function fixDimension(values = values)), equations, variables);
    variables := VariablePointers.mapPtr(variables, function BVariable.mapExp(funcExp = function Replacements.applySimpleExp(replacements = values), mapFunc = Expression.map));
    equations := EquationPointers.mapExp(equations, function Replacements.applySimpleExp(replacements = values));
  end fixParameters;

  function applyToTypes
    "applies the function to the types of all variables and equations"
    input TypeFunc func;
    input output EquationPointers equations;
    input output VariablePointers variables;
    partial function TypeFunc
      input output Type ty;
    end TypeFunc;
  algorithm
    variables := VariablePointers.map(variables, function Variable.applyToType(func = func));
    variables := VariablePointers.mapPtr(variables, function BVariable.mapExp(funcExp = function Expression.applyToType(func = func), mapFunc = Expression.map));
    EquationPointers.mapPtr(equations, function Equation.applyToType(func = func));
    equations := EquationPointers.mapExp(equations, function Expression.applyToType(func = func));
    EquationPointers.mapRes(equations, function BVariable.applyToType(func = func));
  end applyToTypes;

  function balanceKept
    "true if the difference of the numbers of equations and unknowns is the same
    for the analysis size and the actual size"
    input EquationPointers equations;
    input VariablePointers unknowns;
    output Boolean b;
  protected
    Integer diff_opt = 0, diff = 0;
    Variable var;
  algorithm
    ErrorExt.setCheckpoint(getInstanceName());
    try
      for eqn_ptr in EquationPointers.toList(equations) loop
        if not Equation.isInitial(eqn_ptr) then
          diff_opt := diff_opt + Equation.size(eqn_ptr, true);
          diff := diff + Equation.size(eqn_ptr, false);
        end if;
      end for;
      // variables with a binding get their binding equation later
      for var_ptr in VariablePointers.toList(unknowns) loop
        var := Pointer.access(var_ptr);
        if not Binding.isBound(var.binding) then
          diff_opt := diff_opt - BVariable.size(var_ptr, true);
          diff := diff - BVariable.size(var_ptr, false);
        end if;
      end for;
      // only meaningful if the count is exact for the actual size
      b := diff <> 0 or diff_opt == 0;
    else
      b := true;
    end try;
    ErrorExt.rollBack(getInstanceName());
  end balanceKept;

  function parameterValue
    "the value of a resizable parameter before resizing"
    input ComponentRef cref;
    input UnorderedMap<ComponentRef, Expression> real_values "cache";
    output Integer value;
  protected
    Variable var;
    Expression exp, value_exp;
  algorithm
    if UnorderedMap.contains(cref, real_values) then
      Expression.INTEGER(value) := UnorderedMap.getOrFail(cref, real_values);
      return;
    end if;
    var := Pointer.access(BVariable.getVarPointer(cref, sourceInfo()));
    exp := Expression.map(Binding.getExp(var.binding), function resolveParameterValue(real_values = real_values));
    exp := SimplifyExp.simplify(exp);
    // the elements of a component array have the same size (e.g. {3 for $f1 in 1:2})
    exp := match exp
      case Expression.CALL(call = Call.TYPED_ARRAY_CONSTRUCTOR(exp = value_exp as Expression.INTEGER())) then value_exp;
      case Expression.ARRAY() guard(arrayLength(exp.elements) > 0 and Array.all(exp.elements, function Expression.isEqual(exp2 = exp.elements[1])))
        then exp.elements[1];
      else exp;
    end match;
    value := match exp
      case Expression.INTEGER() then exp.value;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the value of " + ComponentRef.toString(cref) + " could not be evaluated: " + Expression.toString(exp)});
      then fail();
    end match;
    UnorderedMap.add(cref, Expression.INTEGER(value), real_values);
  end parameterValue;

  function resolveParameterValue
    "needs to be mapped with Expression.map()"
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> real_values;
  algorithm
    exp := match exp
      case Expression.CREF(ty = Type.INTEGER()) guard(BVariable.checkCref(exp.cref, BVariable.isParamOrConst, sourceInfo()))
        then Expression.INTEGER(parameterValue(exp.cref, real_values));
      else exp;
    end match;
  end resolveParameterValue;

  function fixDimension
    input output Dimension dim;
    input UnorderedMap<ComponentRef, Expression> values;
  protected
    Expression exp;
  algorithm
    dim := match dim
      case Dimension.RESIZABLE() algorithm
        exp := Expression.map(dim.exp, function Replacements.applySimpleExp(replacements = values));
        exp := SimplifyExp.simplify(exp);
      then match exp
        case Expression.INTEGER() then Dimension.fromInteger(exp.value, dim.var);
        else Dimension.RESIZABLE(dim.size, dim.opt_size, exp, dim.var);
      end match;
      else dim;
    end match;
  end fixDimension;

  function findOptimalResizableValues
    input output Equation eqn;
    input UnorderedSet<ComponentRef> parameters;
    input UnorderedSet<ComponentRef> min_parameters;
    input UnorderedMap<ComponentRef, Expression> optimal_values;
    input UnorderedMap<Expression, ParameterList> c2pi;
    input UnorderedMap<Expression, ParameterList> c2pe;
  protected
    UnorderedMap<ComponentRef, Expression> resizables, replacements;
    UnorderedMap<ComponentRef, Occurences> occs;
    UnorderedSet<ComponentRef> constrained_vars = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    Dimension lhs_dim, rhs_dim;
    Expression const;
  algorithm
    if debug then
      print("[debug] checking equation:\n" + Equation.toString(eqn) + "\n");
    end if;

    () := match eqn
      // Main Routine: collect iterators and resizable parameter constraints and target equations
      case Equation.FOR_EQUATION() algorithm
        resizables    := getResizableIterators(eqn.iter);
        replacements  := getVarReplacements(eqn.iter);

        // add all resizable iterators with empty occurence sets to intialize
        occs := UnorderedMap.new<Occurences>(ComponentRef.hash, ComponentRef.isEqual);
        for res in UnorderedMap.keyList(resizables) loop
          UnorderedMap.add(res, UnorderedSet.new(Expression.hash, Expression.isEqual), occs);
        end for;

        // fill the occurence sets traversing the body of the equation
        for body in eqn.body loop
          Equation.map(body, function collectOccurences(occs = occs));
          // the branches of if-expressions are guarded by their conditions (e.g. x[i + 1] for i < n)
          Equation.map(body, function collectUnguardedVars(func = BVariable.isArray, collector = constrained_vars), NONE(), Expression.fakeMap);
        end for;
        findOptimalValue(eqn, occs, resizables, parameters, min_parameters, optimal_values, c2pi);
        UnorderedSet.fold(constrained_vars, function addVariableConstraint(eqn = eqn, replacements = SOME(replacements)), c2pi);
      then ();

      case Equation.ARRAY_EQUATION() algorithm
        Equation.map(eqn, function collectVars(func = BVariable.isResizable, collector = constrained_vars));
        UnorderedSet.fold(constrained_vars, function addVariableConstraint(eqn = eqn, replacements = NONE()), c2pi);
        for tpl in List.zip(Type.arrayDims(Expression.typeOf(eqn.lhs)), Type.arrayDims(Expression.typeOf(eqn.rhs))) loop
          (lhs_dim, rhs_dim) := tpl;
          if Dimension.isResizable(lhs_dim) or Dimension.isResizable(rhs_dim) then
            const := Expression.MULTARY({Dimension.sizeExp(lhs_dim)}, {Dimension.sizeExp(rhs_dim)}, Operator.makeAdd(Type.INTEGER()));
            try
              addConstraint(const, NONE(), c2pe, Expression.isZero, "array dimension", "=");
              Expression.map(const, function collectResizables(collector = parameters));
            else
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed.\nViolation of implicit constraint `" + Dimension.toString(lhs_dim) + " = " + Dimension.toString(rhs_dim)
                + "` for LHS and RHS type dimensions in equation:\n" + Equation.toString(eqn)});
              fail();
            end try;
          end if;
        end for;
      then ();

      else algorithm
        // create dummy replacements (no iterators to replace)
        Equation.map(eqn, function collectVars(func = BVariable.isResizable, collector = constrained_vars));
        // subs: [n] dim [m] --> m >= n --> implication on split?
        // subs: [10] dim [m] --> m >= 10 also implication on split values
        UnorderedSet.fold(constrained_vars, function addVariableConstraint(eqn = eqn, replacements = NONE()), c2pi);
      then ();
    end match;

    if debug then
      print("\n");
    end if;
  end findOptimalResizableValues;

  function getResizableIterators
    input Iterator iter;
    output UnorderedMap<ComponentRef, Expression> resizables = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    list<ComponentRef> names;
    list<Expression> ranges;
  algorithm
    (names, ranges) := Iterator.getFrames(iter);
    for tpl in List.zip(names, ranges) loop
      if iteratorIsResizable(Util.tuple22(tpl)) then
        UnorderedMap.add(Util.tuple21(tpl), Util.tuple22(tpl), resizables);
      end if;
    end for;
  end getResizableIterators;

  function getVarReplacements
    input Iterator iter;
    output UnorderedMap<ComponentRef, Expression> replacements = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    list<ComponentRef> names;
    list<Expression> ranges;
    ComponentRef name;
    Expression range, max_call;
  algorithm
    (names, ranges) := Iterator.getFrames(iter);
    for tpl in List.zip(names, ranges) loop
      (name, range) := tpl;
      () := match range
        case Expression.RANGE() algorithm
          if isSome(range.step) and Expression.isNegative(Util.getOption(range.step)) then
            UnorderedMap.add(name, range.start, replacements);
          elseif isNone(range.step) or Expression.isPositive(Util.getOption(range.step)) then
            UnorderedMap.add(name, range.stop, replacements);
          else
            max_call := Expression.CALL(Call.makeTypedCall(
              fn          = NFBuiltinFuncs.MAX_INT,
              args        = {range.start, range.stop},
              variability = Expression.variability(range.start),
              purity      = NFPrefixes.Purity.PURE
            ));
            UnorderedMap.add(name, max_call, replacements);
          end if;
        then ();
        else ();
      end match;
    end for;
  end getVarReplacements;

public
  function restrictedFors
    "the iterations of a for-equation with a scalar body in indices (at the
     analysis sizes) as for-equations over symbolic sub-ranges, one per box.
     NONE() if it is no such equation, a box can not be restricted or the
     equation is not resizable and onlyResizable is true."
    input Pointer<Equation> eqn_ptr;
    input list<Integer> indices;
    input Pointer<Integer> eq_index;
    input String str "name prefix of the new equations";
    input Boolean onlyResizable = true;
    output Option<list<Pointer<Equation>>> eqns = NONE();
  protected
    Equation eqn = Pointer.access(eqn_ptr);
    list<Option<Iterator>> iters;
    list<Pointer<Equation>> acc = {};
    Pointer<Equation> new_ptr;
  algorithm
    () := match eqn
      case Equation.FOR_EQUATION() guard (not onlyResizable or Iterator.isResizable(eqn.iter)) and
          Equation.size(eqn_ptr, true) == Iterator.size(eqn.iter, true) algorithm
        iters := list(restrictIterator(eqn.iter, part) for part in boxes(indices, Iterator.sizes(eqn.iter, true)));
        if not List.any(iters, isNone) then
          for iter in iters loop
            eqn.iter := Util.getOption(iter);
            eqn.size := Iterator.size(eqn.iter);
            new_ptr := Pointer.create(eqn);
            Equation.createName(new_ptr, eq_index, str);
            acc := new_ptr :: acc;
          end for;
          eqns := SOME(listReverse(acc));
        end if;
      then ();
      else ();
    end match;
  end restrictedFors;

  function pointValues
    "the values of the iterators in one iteration (flat index at the analysis sizes),
     symbolic for resizable ranges (see restrictIterator). NONE() if a position is ambiguous."
    input Iterator iter;
    input Integer index;
    output Option<UnorderedMap<ComponentRef, Expression>> values = NONE();
  protected
    list<ComponentRef> names;
    list<Expression> ranges, starts = {};
  algorithm
    () := match restrictIterator(iter, {index})
      local
        Iterator point;
      case SOME(point) algorithm
        (names, ranges, _) := Iterator.getFrames(point);
        for range in ranges loop
          starts := match range
            case Expression.RANGE() then range.start :: starts;
            else algorithm return; then starts;
          end match;
        end for;
        values := SOME(UnorderedMap.fromLists(names, listReverse(starts), ComponentRef.hash, ComponentRef.isEqual));
      then ();
      else ();
    end match;
  end pointValues;

  function bindCref
    "the cref with the iterators in its subscripts replaced by their values"
    input output ComponentRef cref;
    input UnorderedMap<ComponentRef, Expression> values;
  protected
    Expression exp;
  algorithm
    exp := Expression.map(Expression.fromCref(cref), function bindIterator(values = values));
    exp := SimplifyExp.simplify(SimplifyExp.combineBinaries(SimplifyExp.simplify(exp)));
    if Expression.isCref(exp) then
      cref := Expression.toCref(exp);
    end if;
  end bindCref;

  function bindIterator
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> values;
  algorithm
    exp := match exp
      case Expression.CREF() then UnorderedMap.getOrDefault(exp.cref, values, exp);
      else exp;
    end match;
  end bindIterator;

  function restrictIterator
    "The iterator restricted to the box of iterations given by flat slice indices
     at the analysis sizes (zero based, last frame fastest). Positions near the
     start of a range are counted from its start, positions near its end from
     its stop, so the restriction holds for every value of the resizable
     parameters. NONE() if the indices are no box or a bound is ambiguous."
    input Iterator iter;
    input list<Integer> indices;
    output Option<Iterator> res = NONE();
  protected
    list<ComponentRef> names;
    list<Expression> ranges, new_ranges = {};
    list<Option<Iterator>> maps;
    array<Integer> sizes, lo, hi;
    list<Integer> uniq;
    Integer n, tmp, p, count = 1;
    Option<Expression> range;
  algorithm
    (names, ranges, maps) := Iterator.getFrames(iter);
    if listEmpty(indices) or List.any(maps, isSome) then
      return;
    end if;
    sizes := listArray(list(Expression.rangeSize(r, true) for r in ranges));
    n := arrayLength(sizes);
    lo := arrayCopy(sizes);
    hi := arrayCreate(n, -1);
    uniq := UnorderedSet.toList(UnorderedSet.fromList(indices, Util.id, intEq));
    for idx in uniq loop
      tmp := idx;
      for d in n:-1:1 loop
        p := mod(tmp, sizes[d]);
        tmp := intDiv(tmp, sizes[d]);
        lo[d] := intMin(lo[d], p);
        hi[d] := intMax(hi[d], p);
      end for;
      if tmp <> 0 then
        return;
      end if;
    end for;
    for d in 1:n loop
      count := count * (hi[d] - lo[d] + 1);
    end for;
    if count <> listLength(uniq) then
      return;
    end if;
    for d in 1:n loop
      range := restrictedRange(listGet(ranges, d), lo[d], hi[d], sizes[d]);
      if isNone(range) then
        return;
      end if;
      new_ranges := Util.getOption(range) :: new_ranges;
    end for;
    res := SOME(Iterator.fromFrames(List.zip3(names, listReverse(new_ranges), maps)));
  end restrictIterator;

  function sliceAttribute
    "the attribute of the box elements, e.g. the start values of x[2:N] for $RZ"
    input output Expression exp;
    input list<Subscript> subs;
  protected
    Integer n = Type.dimensionCount(Expression.typeOf(exp));
    Call call;
    list<tuple<InstNode, Expression>> iters = {};
    list<Subscript> rest;
    Expression range;
    Boolean ok = true;
  algorithm
    if n == 0 then return; end if;
    // an attribute with fewer dimensions applies to the trailing ones
    rest := List.lastN(subs, n);
    exp := match exp
      // {e for i in 1:n}[s:t] -> {e for i in s:t}, the last iterator belongs to the first dimension
      case Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR()) guard(listLength(call.iters) == n) algorithm
        for tpl in listReverse(call.iters) loop
          range := match (Util.tuple22(tpl), listHead(rest))
            local
              Expression slice;
            case (_, Subscript.WHOLE()) then Util.tuple22(tpl);
            case (Expression.RANGE(start = Expression.INTEGER(1), step = NONE()), Subscript.SLICE(slice = slice as Expression.RANGE())) then slice;
            else algorithm ok := false; then Util.tuple22(tpl);
          end match;
          iters := (Util.tuple21(tpl), range) :: iters;
          rest := listRest(rest);
        end for;
        call.iters := iters;
        call.ty := Type.ARRAY(Type.arrayElementType(call.ty), list(Type.nthDimension(Expression.typeOf(Util.tuple22(t)), 1) for t in listReverse(iters)));
      then if ok then Expression.CALL(call) else Expression.applySubscripts(List.lastN(subs, n), exp);
      else Expression.applySubscripts(rest, exp);
    end match;
  end sliceAttribute;

  function boxes
    "splits flat indices (zero based, last dimension fastest) of an array with
     the given sizes into boxes, ordered by their first index"
    input list<Integer> indices;
    input list<Integer> sizes;
    output list<list<Integer>> parts = {};
  protected
    list<list<Integer>> locs;
  algorithm
    locs := list(indexLocation(i, sizes) for i in List.sort(UnorderedSet.toList(UnorderedSet.fromList(indices, Util.id, intEq)), intGt));
    for spec in boxSpecs(locs) loop
      parts := boxIndices(spec, sizes) :: parts;
    end for;
    parts := List.sort(parts, function boxGreater());
  end boxes;

  function boxGreater
    input list<Integer> a;
    input list<Integer> b;
    output Boolean res = listHead(a) > listHead(b);
  end boxGreater;

  function indexLocation
    "zero based location of a flat index, last dimension fastest"
    input Integer index;
    input list<Integer> sizes;
    output list<Integer> loc = {};
  protected
    Integer tmp = index;
  algorithm
    for s in listReverse(sizes) loop
      loc := mod(tmp, s) :: loc;
      tmp := intDiv(tmp, s);
    end for;
  end indexLocation;

  function boxSpecs
    "the locations as boxes of (first, last) per dimension: groups of the first
     coordinate with equal boxes of the others are merged"
    input list<list<Integer>> locs;
    output list<list<tuple<Integer, Integer>>> specs = {};
  protected
    type Locations = list<list<Integer>>;
    UnorderedMap<Integer, Locations> groups = UnorderedMap.new<Locations>(Util.id, intEq);
    list<Integer> values;
    list<list<tuple<Integer, Integer>>> sub, prev_sub = {};
    Integer lo = -1, hi = -1;
    String key, prev_key = "#none";
  algorithm
    if listEmpty(locs) then
      return;
    elseif listEmpty(listHead(locs)) then
      specs := {{}};
      return;
    end if;
    for loc in locs loop
      UnorderedMap.add(listHead(loc), listRest(loc) :: UnorderedMap.getOrDefault(listHead(loc), groups, {}), groups);
    end for;
    values := List.sort(UnorderedMap.keyList(groups), intGt);
    for v in values loop
      sub := boxSpecs(listReverse(UnorderedMap.getOrFail(v, groups)));
      key := specString(sub);
      if v == hi + 1 and key == prev_key then
        hi := v;
      else
        specs := addSpecs(lo, hi, prev_sub, specs);
        (lo, hi, prev_sub, prev_key) := (v, v, sub, key);
      end if;
    end for;
    specs := listReverse(addSpecs(lo, hi, prev_sub, specs));
  end boxSpecs;

  function addSpecs
    input Integer lo;
    input Integer hi;
    input list<list<tuple<Integer, Integer>>> sub;
    input output list<list<tuple<Integer, Integer>>> specs;
  algorithm
    if lo >= 0 then
      for s in sub loop
        specs := ((lo, hi) :: s) :: specs;
      end for;
    end if;
  end addSpecs;

  function specString
    input list<list<tuple<Integer, Integer>>> specs;
    output String str = stringDelimitList(list(stringDelimitList(list(intString(Util.tuple21(t)) + ":" + intString(Util.tuple22(t)) for t in s), ",") for s in specs), ";");
  end specString;

  function boxIndices
    "the flat indices of a box"
    input list<tuple<Integer, Integer>> spec;
    input list<Integer> sizes;
    output list<Integer> indices = {0};
  protected
    Integer lo, hi;
  algorithm
    for tpl in List.zip(spec, sizes) loop
      ((lo, hi), _) := tpl;
      indices := List.flatten(list(list(i * Util.tuple22(tpl) + p for p in lo:hi) for i in indices));
    end for;
  end boxIndices;

  function restrictedRange
    "the positions lo..hi (zero based) of a range with n elements at the analysis sizes"
    input Expression range;
    input Integer lo;
    input Integer hi;
    input Integer n;
    output Option<Expression> res = NONE();
  protected
    Option<Expression> start, stop;
    Expression size_exp;
    Dimension dim;
  algorithm
    () := match range
      case Expression.RANGE() guard isNone(range.step) or Expression.isOne(Util.getOption(range.step)) algorithm
        if lo == 0 and hi == n - 1 then
          res := SOME(range);
          return;
        end if;
        start := rangeBound(lo, n, range.start, range.stop);
        stop := rangeBound(hi, n, range.start, range.stop);
        if isNone(start) or isNone(stop) then
          return;
        end if;
        size_exp := SimplifyExp.simplify(Expression.MULTARY({Util.getOption(stop), Expression.INTEGER(1)}, {Util.getOption(start)}, Operator.makeAdd(Type.INTEGER())));
        dim := match Type.nthDimension(range.ty, 1)
          // the bounds keep their distance to the end they are counted from
          case dim as Dimension.RESIZABLE()
          then Dimension.RESIZABLE(originalPosition(hi, n, dim.size) - originalPosition(lo, n, dim.size) + 1, SOME(hi - lo + 1), size_exp, dim.var);
          else Dimension.fromInteger(hi - lo + 1);
        end match;
        res := SOME(Expression.RANGE(Type.ARRAY(Type.INTEGER(), {dim}), Util.getOption(start), NONE(), Util.getOption(stop)));
      then ();
      else ();
    end match;
  end restrictedRange;

  function originalPosition
    "position p (zero based) of a range with n elements at the analysis sizes for
     the original size n_orig, counted from the same end as in rangeBound"
    input Integer p;
    input Integer n;
    input Integer n_orig;
    output Integer p_orig = if p < n - 1 - p then p else n_orig - n + p;
  end originalPosition;

  function rangeBound
    "position p (zero based) of a range with n elements, counted from the nearer end"
    input Integer p;
    input Integer n;
    input Expression start;
    input Expression stop;
    output Option<Expression> bound;
  algorithm
    if Expression.isInteger(start) and Expression.isInteger(stop) then
      bound := SOME(Expression.INTEGER(Expression.integerValue(start) + p));
    elseif p < n - 1 - p then
      bound := SOME(SimplifyExp.simplify(Expression.MULTARY({start, Expression.INTEGER(p)}, {}, Operator.makeAdd(Type.INTEGER()))));
    elseif p > n - 1 - p then
      bound := SOME(SimplifyExp.simplify(Expression.MULTARY({stop}, {Expression.INTEGER(n - 1 - p)}, Operator.makeAdd(Type.INTEGER()))));
    else
      bound := NONE();
    end if;
  end rangeBound;

protected

  function iteratorIsResizable
    input Expression range;
    output Boolean b = Expression.fold(range, expContainsResizable, false);
  end iteratorIsResizable;

  function expContainsResizable
    "needs to be mapped with Expression.fold()"
    input Expression exp;
    input output Boolean b;
  algorithm
    if not b then
      b := match exp
        case Expression.CREF() then BVariable.checkCref(exp.cref, BVariable.isResizableParameter, sourceInfo());
        else false;
      end match;
    end if;
  end expContainsResizable;

  function collectResizables
    "needs to be mapped with Expression.map()"
    input output Expression exp;
    input UnorderedSet<ComponentRef> collector;
  algorithm
    () := match exp
      case Expression.CREF() guard(BVariable.checkCref(exp.cref, BVariable.isResizableParameter, sourceInfo())) algorithm
        UnorderedSet.add(exp.cref, collector);
      then ();
      else ();
    end match;
  end collectResizables;

  function collectOccurences
    input output Expression exp;
    input UnorderedMap<ComponentRef, Occurences> occs;
  algorithm
    () := match exp
      case Expression.CREF() algorithm
        ComponentRef.mapSubscripts(exp.cref, function collectOccurencesSubscript(occs = occs));
      then ();
      else ();
    end match;
  end collectOccurences;

  function collectOccurencesSubscript
    input output Subscript sub;
    input UnorderedMap<ComponentRef, Occurences> occs;
  protected
    UnorderedSet<ComponentRef> acc = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    Expression subExp;
  algorithm
    Subscript.mapExp(sub, function collectOccurencesSubscriptExp(occs = occs, acc = acc));
    if not UnorderedSet.isEmpty(acc) then
      subExp := Subscript.toExp(sub);
      acc := UnorderedSet.selfMap(acc, function addOccurence(subExp = subExp, occs = occs));
    end if;
  end collectOccurencesSubscript;

  function collectOccurencesSubscriptExp
    input output Expression exp;
    input UnorderedMap<ComponentRef, Occurences> occs;
    input UnorderedSet<ComponentRef> acc;
  algorithm
    () := match exp
      case Expression.CREF() guard(UnorderedMap.contains(exp.cref, occs)) algorithm
        UnorderedSet.add(exp.cref, acc);
      then ();
      else ();
    end match;
  end collectOccurencesSubscriptExp;

  function addOccurence
    input output ComponentRef iter;
    input Expression subExp;
    input UnorderedMap<ComponentRef, Occurences> occs;
  protected
    UnorderedSet<Expression> local_occ = UnorderedMap.getSafe(iter, occs, sourceInfo());
  algorithm
    UnorderedSet.add(subExp, local_occ);
  end addOccurence;

  function isVarOrRecordOf
    "true if candidate is var_ptr or a record that contains it"
    input Pointer<Variable> candidate;
    input Pointer<Variable> var_ptr;
    output Boolean b = BVariable.equalName(candidate, var_ptr);
  protected
    Option<Pointer<Variable>> parent = BVariable.getParent(var_ptr);
  algorithm
    while not b and isSome(parent) loop
      b := BVariable.equalName(candidate, Util.getOption(parent));
      parent := BVariable.getParent(Util.getOption(parent));
    end while;
  end isVarOrRecordOf;

  function collectVars
    input output Expression exp;
    input BVariable.checkVar func;
    input UnorderedSet<ComponentRef> collector;
  algorithm
    () := match exp
      case Expression.CREF() guard(func(BVariable.getVarPointer(exp.cref, sourceInfo()))) algorithm
        UnorderedSet.add(exp.cref, collector);
      then ();
      else();
    end match;
  end collectVars;

  function collectUnguardedVars
    "collectVars without the branches of if-expressions"
    input output Expression exp;
    input BVariable.checkVar func;
    input UnorderedSet<ComponentRef> collector;
  algorithm
    () := match exp
      case Expression.IF() algorithm
        collectUnguardedVars(exp.condition, func, collector);
      then ();
      case Expression.CREF() algorithm
        collectVars(exp, func, collector);
      then ();
      else algorithm
        Expression.mapShallow(exp, function collectUnguardedVars(func = func, collector = collector));
      then ();
    end match;
  end collectUnguardedVars;

  function findOptimalValue
    input Equation eqn;
    input UnorderedMap<ComponentRef, Occurences> occs;
    input UnorderedMap<ComponentRef, Expression> resizables;
    input UnorderedSet<ComponentRef> parameters;
    input UnorderedSet<ComponentRef> min_parameters;
    input UnorderedMap<ComponentRef, Expression> optimal_values;
    input UnorderedMap<Expression, ParameterList> c2pi;
  protected
    Expression range, target;
    UnorderedSet<ComponentRef> local_parameters;
    DifferentiationArguments args;
  algorithm
    for cref in UnorderedMap.keyList(occs) loop
      range := UnorderedMap.getSafe(cref, resizables, sourceInfo());
      Expression.map(range, function collectResizables(collector = parameters));
      () := match range
        case Expression.RANGE() algorithm
          // optimization target function (minimum)
          // min! f(x) = stop - start
          target := Expression.MULTARY({range.stop}, {range.start}, Operator.makeAdd(Type.INTEGER()));
          target := SimplifyExp.simplify(target);

          // collect local parameters and merge with global parameters
          local_parameters := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
          Expression.map(range, function collectResizables(collector = local_parameters));
          UnorderedSet.merge(parameters, local_parameters);

          // differentiate the target by all contained parameters to determine initial values
          args := DifferentiationArguments.simpleCref(cref);
          local_parameters := UnorderedSet.selfMap(local_parameters, function getInitialValues(target = target, args = args, min_parameters = min_parameters, optimal_values = optimal_values));

          getRangeConstraint(range.start, range.step, range.stop, local_parameters, c2pi, "equation");
        then ();
        else ();
      end match;
    end for;
  end findOptimalValue;

  function getRangeConstraint
    input Expression start;
    input Option<Expression> step_opt;
    input Expression stop;
    input UnorderedSet<ComponentRef> parameters;
    input UnorderedMap<Expression, ParameterList> c2pi;
    input String const_kind;
  protected
    Expression step, target, distance_const;
  algorithm
    step := Util.getOptionOrDefault(step_opt, Expression.INTEGER(1));
    target := Expression.MULTARY({stop}, {start}, Operator.makeAdd(Type.INTEGER()));

    // the optimal distance constraint
    // 2 - (stop - start)/start <= 0
    // ToDo: reduce the constant to 1. current structures do not support size 1 for loops well
    distance_const := Expression.MULTARY({Expression.INTEGER(2)}, {Expression.MULTARY({target}, {step}, Operator.makeMul(Type.INTEGER()))}, Operator.makeAdd(Type.INTEGER()));
    distance_const := SimplifyExp.simplify(distance_const);
    distance_const := SimplifyExp.combineBinaries(distance_const);
    distance_const := SimplifyExp.simplify(distance_const);
    UnorderedMap.add(distance_const, UnorderedSet.toList(parameters), c2pi);
    if debug then
      print("[debug] adding " + const_kind + " constraint: 0 >= " + Expression.toString(distance_const) + "\n");
    end if;
  end getRangeConstraint;

  function getFactor
    input Expression exp;
    input DifferentiationArguments args;
    input Option<Integer> opt_factor;
    output Integer factor;
  protected
    Expression diff;
  algorithm
    diff := Differentiate.differentiateExpression(exp, args);
    diff := SimplifyExp.simplify(diff);
    factor := Expression.integerValueOrDefault(diff, 0);

    if isSome(opt_factor) and factor <> Util.getOption(opt_factor) then
      factor := 0;
    end if;
  end getFactor;

  function getShift
    input Expression exp;
    input ComponentRef cref;
    output Expression shift;
  algorithm
    shift := Replacements.single(exp, Expression.CREF(Type.INTEGER(), cref), Expression.INTEGER(0));
    shift := SimplifyExp.simplify(shift);
  end getShift;

  function getDistance
    input ComponentRef cref;
    input Expression exp;
    input DifferentiationArguments args;
    input output Option<Integer> opt_factor;
    input output Integer min_distance;
    input output Integer max_distance;
  protected
    Expression shift;
    Integer factor, distance;
  algorithm
    if isNone(opt_factor) or Util.getOption(opt_factor) <> 0 then
      factor := getFactor(exp, args, opt_factor);

      if factor <> 0 then
        // if the factor checks out, get shift and update min and max
        shift := getShift(exp, cref);
        try
          // the shift has to be a single integer value
          Expression.INTEGER(distance) := shift;
          if isNone(opt_factor) then
            min_distance := distance;
            max_distance := distance;
            opt_factor := SOME(factor);
          else
            min_distance := intMin(distance, min_distance);
            max_distance := intMax(distance, max_distance);
          end if;
        else
          // failed
          min_distance := 0;
          max_distance := 0;
          opt_factor := SOME(0);
        end try;
      else
        // failed
        min_distance := 0;
        max_distance := 0;
        opt_factor := SOME(0);
      end if;
    end if;
  end getDistance;

  function addVariableConstraint
    input ComponentRef cref;
    input Equation eqn "for debugging only";
    input Option<UnorderedMap<ComponentRef, Expression>> replacements;
    input output UnorderedMap<Expression, ParameterList> c2pi;
  protected
    Variable var = Pointer.access(BVariable.getVarPointer(cref, sourceInfo()));
    list<Dimension> dims = Type.arrayDims(var.ty);
    list<Subscript> subs = ComponentRef.subscriptsAllWithWholeFlat(cref); // needs list reverse?
    Dimension dim;
    Subscript sub;
    Expression sub_exp, const;
    Operator op = Operator.makeAdd(Type.INTEGER());
  algorithm
    for tpl in List.zip(dims, subs) loop
      (dim, sub) := tpl;
      // a whole dimension (x[:]) is within the dimension by definition
      if not Subscript.isWhole(sub) then
        sub_exp := Subscript.toExp(sub);
        const   := Expression.MULTARY({sub_exp}, {Dimension.sizeExp(dim)}, op);
        try
          addConstraint(const, replacements, c2pi, Expression.isNonPositive, ComponentRef.toString(cref) + " (variable)", ">=");
        else
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed.\nViolation of implicit constraint `" + Dimension.toString(dim) + " >= " + Subscript.toString(sub)
            + "` for component reference `" + ComponentRef.toString(cref) + "` of variable `" + Variable.toString(Pointer.access(BVariable.getVarPointer(cref, sourceInfo()))) + "`\nin equation:\n" + Equation.toString(eqn)});
          fail();
        end try;
      end if;
      const   := Expression.MULTARY({Expression.INTEGER(1)}, {Dimension.sizeExp(dim)}, op);
      try
        addConstraint(const, replacements, c2pi, Expression.isNonPositive, ComponentRef.toString(cref) + " (variable)", ">=");
      else
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed.\nViolation of implicit constraint `" + Dimension.toString(dim) + " >= 1"
          + "` for component reference `" + ComponentRef.toString(cref) + "` of variable `" + Variable.toString(Pointer.access(BVariable.getVarPointer(cref, sourceInfo()))) + "`\nin equation:\n" + Equation.toString(eqn)});
        fail();
      end try;
    end for;
  end addVariableConstraint;

  function addConstraint
    input Expression old_const;
    input Option<UnorderedMap<ComponentRef, Expression>> replacements;
    input UnorderedMap<Expression, ParameterList> c2p;
    input checkFunc func "checks validity of redundant constraints";
    input String const_kind "only for debugging: words to describe the kind of constraint";
    input String eq_kind "only for debugging: in/equality symbols (=, >=, <=, >, <)";
    partial function checkFunc
      input Expression exp;
      output Boolean b;
    end checkFunc;
  protected
    Expression const, diff;
    UnorderedSet<ComponentRef> parameters;
    list<ComponentRef> params;
    Boolean redundant;
    DifferentiationArguments args;
    UnorderedMap<ComponentRef, Expression> zero_replacements;
  algorithm
    if isSome(replacements) then
      const := Expression.map(old_const, function Replacements.applySimpleExp(replacements = Util.getOption(replacements)));
    else
      const := old_const;
    end if;

    const := Expression.map(const, function addRangeConstraints(replacements = replacements, c2p = c2p, func = func, const_kind = const_kind, eq_kind = eq_kind));

    parameters := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    Expression.map(const, function collectResizables(collector = parameters));
    params := UnorderedSet.toList(parameters);

    redundant := true;
    for p in params loop
      args := DifferentiationArguments.simpleCref(p);
      diff := Differentiate.differentiateExpression(const, args);
      diff := SimplifyExp.simplify(diff);
      if not Expression.isZero(diff) then
        redundant := false; break;
      end if;
    end for;

    if not redundant then
      UnorderedMap.add(const, params, c2p);
    else
      zero_replacements := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
      for p in params loop
        UnorderedMap.add(p, Expression.INTEGER(0), zero_replacements);
      end for;
      const := Expression.map(const, function Replacements.applySimpleExp(replacements = zero_replacements));
      const := SimplifyExp.simplify(const);
      // Only fail for literals: symbolic CREFs remaining after replacement are inner iterators
      // (e.g. sum/product) whose bounds are guaranteed by their own range expression.
      if not func(const) and Expression.isLiteral(const) then fail(); end if;
    end if;

    if debug then
      if redundant then
        print("[debug] not adding redundant " + const_kind + " constraint: 0 " + eq_kind + " " + Expression.toString(old_const) + " simplified to: 0 " + eq_kind + " " + Expression.toString(const) + "\n");
      else
        print("[debug] adding " + const_kind + " constraint: 0 " + eq_kind + " " + Expression.toString(old_const) + " simplified to: 0 " + eq_kind + " " + Expression.toString(const) + "\n");
      end if;
    end if;
  end addConstraint;

  function addRangeConstraints
    input output Expression exp;
    input Option<UnorderedMap<ComponentRef, Expression>> replacements;
    input UnorderedMap<Expression, ParameterList> c2p;
    input checkFunc func "checks validity of redundant constraints";
    input String const_kind "only for debugging: words to describe the kind of constraint";
    input String eq_kind "only for debugging: in/equality symbols (=, >=, <=, >, <)";
    partial function checkFunc
      input Expression exp;
      output Boolean b;
    end checkFunc;
  protected
    UnorderedSet<ComponentRef> parameters;
  algorithm
    exp := match exp
      case Expression.RANGE() algorithm
        // collect local parameters
        parameters := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        Expression.map(exp, function collectResizables(collector = parameters));
        getRangeConstraint(exp.start, exp.step, exp.stop, parameters, c2p, "variable");
      then Expression.rangeSizeExp(exp);
      else exp;
    end match;
  end addRangeConstraints;

  function getInitialValues
    input output ComponentRef cref;
    input Expression target;
    input DifferentiationArguments args;
    input UnorderedSet<ComponentRef> min_parameters;
    input UnorderedMap<ComponentRef, Expression> optimal_values;
  protected
    Expression diff, binding;
    Variable var;
  algorithm
    args.diffCref := cref;
    diff := Differentiate.differentiateExpression(target, args);
    diff := SimplifyExp.simplify(diff);

    if Expression.isPositive(diff) then
      // use min value as initial guess
      UnorderedSet.add(cref, min_parameters);
    elseif Expression.isNegative(diff) then
      // use max value as initial guess
    else
      // cannot be determined -> use actual binding value
      var := Pointer.access(BVariable.getVarPointer(cref, sourceInfo()));
      binding := Binding.getExp(var.binding);
      UnorderedMap.add(cref, binding, optimal_values);
    end if;
  end getInitialValues;

  function setInitialValues
    input output ComponentRef cref;
    input UnorderedSet<ComponentRef> min_parameters;
    input UnorderedMap<ComponentRef, Expression> optimal_values;
  protected
    Variable var;
    VariableAttributes attributes;
    Expression value;
  algorithm
    if not UnorderedMap.contains(cref, optimal_values) then
      var := Pointer.access(BVariable.getVarPointer(cref, sourceInfo()));
      value := match var
        case Variable.VARIABLE(backendinfo = BackendInfo.BACKEND_INFO(attributes = attributes as VariableAttributes.VAR_ATTR_INT())) algorithm
          if UnorderedSet.contains(cref, min_parameters) then
            if isSome(attributes.min) then
              value := Binding.getTypedExp(Util.getOption(attributes.min));
            else
              value := Expression.INTEGER(0);
            end if;
          elseif isSome(attributes.max) then
            value := Binding.getTypedExp(Util.getOption(attributes.max));
          else
            value := Expression.INTEGER(0);
          end if;
        then value;
        else Expression.INTEGER(0);
      end match;
      UnorderedMap.add(cref, value, optimal_values);
    end if;
  end setInitialValues;

  function invertConstraintParameterMap
    input UnorderedMap<Expression, ParameterList> c2p;
    input UnorderedSet<ComponentRef> parameters;
    output UnorderedMap<ComponentRef, ConstraintList> p2c = UnorderedMap.new<ConstraintList>(ComponentRef.hash, ComponentRef.isEqual);
  protected
    Expression const;
    list<ComponentRef> params;
  algorithm
    // initializing map
    for param in UnorderedSet.toList(parameters) loop
      UnorderedMap.add(param, {}, p2c);
    end for;

    // inverting map
    for tpl in UnorderedMap.toList(c2p) loop
      (const, params) := tpl;
      for param in params loop
        UnorderedMap.add(param, const :: UnorderedMap.getSafe(param, p2c, sourceInfo()), p2c);
      end for;
    end for;
  end invertConstraintParameterMap;

  function computeOptimalValues
    input UnorderedMap<ComponentRef, Expression> optimal_values;
    input UnorderedMap<Expression, ParameterList> c2pi;
    input UnorderedMap<ComponentRef, ConstraintList> p2ci;
    input UnorderedMap<Expression, ParameterList> c2pe;
    input UnorderedMap<ComponentRef, ConstraintList> p2ce;
  protected
    UnorderedSet<ComponentRef> failed_parameters = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    if debug then
      print("FIXING CONSTRAINTS\n\n");
    end if;
    fixConstraints(optimal_values, c2pi, p2ci, failed_parameters, function intLe(i2 = 0));
    fixConstraints(optimal_values, c2pe, p2ce, failed_parameters, function intEq(i2 = 0));

    if debug then
      print("\n");
    end if;
  end computeOptimalValues;

  function fixConstraints
    input UnorderedMap<ComponentRef, Expression> optimal_values;
    input UnorderedMap<Expression, ParameterList> c2p;
    input UnorderedMap<ComponentRef, ConstraintList> p2c;
    input UnorderedSet<ComponentRef> failed_parameters;
    input checkVal func "function to check if constraint is complied with";
    partial function checkVal
      input Integer i;
      output Boolean b;
    end checkVal;
  protected
    UnorderedSet<Expression> parsed_constraints = UnorderedSet.new(Expression.hash, Expression.isEqual);
    Expression constraint, old_optimal_value;
    list<ComponentRef> crefs;
    Equation eqn, solved_eqn;
    Solve.Status status;
    Integer value;
    Boolean failed;
  algorithm
    // traversing constraints
    for tpl in UnorderedMap.toList(c2p) loop
      (constraint, crefs) := tpl;
      failed := false;
      () := match checkConstraint(constraint, optimal_values)
        // this constraint is not violated
        case SOME(value) guard(func(value)) algorithm
          if debug then
            print(Expression.toString(constraint) + " || is not violated " + intString(value) + "\n");
          end if;
        then ();

        // this constraint is violated
        case SOME(value) algorithm
          if debug then
            print(Expression.toString(constraint) + " || is violated by " + intString(value) + "\n");
          end if;
          // create artificial equation
          eqn := Equation.makeAssignmentEqn(constraint, Expression.INTEGER(0), Iterator.EMPTY(), EquationAttributes.default(EquationKind.DISCRETE, false));
          for cref in crefs loop
            failed := false;
            // solve the artificial equation for cref
            (solved_eqn, status, _) := Solve.solveBody(eqn, cref);
            if status == NBSolve.Status.EXPLICIT then
              // try to used solved value as new parameter value to fulfill constraint
              () := match checkConstraint(Util.getOption(Equation.getRHS(solved_eqn)), optimal_values)
                case SOME(value) algorithm
                  // saving previous optimal value and checking new one
                  old_optimal_value := UnorderedMap.getSafe(cref, optimal_values, sourceInfo());
                  UnorderedMap.add(cref, Expression.INTEGER(value), optimal_values);

                  // check all constraints of this parameter
                  for cons in UnorderedMap.getSafe(cref, p2c, sourceInfo()) loop
                    if UnorderedSet.contains(constraint, parsed_constraints) and not func(Util.getOptionOrDefault(checkConstraint(cons, optimal_values), 1)) then
                      failed := true;
                      break;
                    end if;
                  end for;

                  // if this parameter would violate any old constraint, use old value and check next parameter
                  if failed then
                    UnorderedMap.add(cref, old_optimal_value, optimal_values);
                  end if;
                then ();
                else ();
              end match;
            else
              // if the equation could not be solved, fail
              failed := true;
            end if;

            // this constraint has been resolved if one parameter could be adjusted to fulfill it
            // without breaking other constraints
            if not failed then
              UnorderedSet.add(constraint, parsed_constraints); break;
            end if;
          end for;
        then ();

        // this constraint cannot be determined
        else algorithm
          for cref in crefs loop
            UnorderedSet.add(cref, failed_parameters);
          end for;
        then ();
      end match;

      // this constraint cannot be fixed
      if failed then
        for cref in crefs loop
          UnorderedSet.add(cref, failed_parameters);
        end for;
      end if;
    end for;
  end fixConstraints;

  function checkConstraint
    input Expression constraint;
    input UnorderedMap<ComponentRef, Expression> optimal_values;
    output Option<Integer> value;
  protected
    Expression replaced;
  algorithm
    replaced := Expression.map(constraint, function Replacements.applySimpleExp(replacements = optimal_values));
    replaced := SimplifyExp.simplify(replaced);
    value := match replaced
      case Expression.INTEGER() then SOME(replaced.value);
      else NONE();
    end match;
  end checkConstraint;

  function updateDimension
    input output Dimension dim;
    input UnorderedMap<ComponentRef, Expression> optimal_values;
  algorithm
    dim := match dim
      case Dimension.RESIZABLE() algorithm
        dim.opt_size := checkConstraint(dim.exp, optimal_values);
      then dim;

      else dim;
    end match;
  end updateDimension;

// *****************************
// DEBUGGING TOSTRING FUNCTIONS
// *****************************

  function optimalValuesToString
    "called using -d=dumpResizable"
    input UnorderedMap<ComponentRef, Expression> optimal_values;
    input output String str = StringUtil.headline_2("[dumpResizable] Evaluated Optimal Resizable Parameter Values:") + "\n";
  protected
    ComponentRef param;
    Expression value;
    Variable var;
    list<String> names = {}, old_vals = {}, new_vals = {};
    String name, old, new;
    Integer names_len;
  algorithm
    for tpl in UnorderedMap.toList(optimal_values) loop
      (param, value)  := tpl;
      var             := Pointer.access(BVariable.getVarPointer(param, sourceInfo()));
      names           := ComponentRef.toString(param) :: names;
      new_vals        := Expression.toString(value) :: new_vals;
      old_vals        := Binding.toString(var.binding) :: old_vals;
    end for;

    names_len := max(stringLength(n) for n in names);

    while not listEmpty(names) loop
      name  :: names := names;
      new   :: new_vals := new_vals;
      old   :: old_vals := old_vals;
      str := str + "  " + name + " " + StringUtil.repeat(".", names_len + 5 - stringLength(name)) + " OPTIMAL: " + new + " (ORIGINAL: " + old + ")\n";
    end while;
    str := str + "\n";
  end optimalValuesToString;

  function occurencesToString
    "helper function for debugging"
    input UnorderedMap<ComponentRef, Occurences> occs;
    output String str = "";
  algorithm
    for tpl in UnorderedMap.toList(occs) loop
      str := ComponentRef.toString(Util.tuple21(tpl)) + ": {" + UnorderedSet.toString(Util.tuple22(tpl), Expression.toString, ", ") + "}\n";
    end for;
  end occurencesToString;

  function distancesToString
    "helper function for debugging"
    input tuple<ComponentRef, Integer> tpl;
    output String str = ComponentRef.toString(Util.tuple21(tpl)) + ":" + intString(Util.tuple22(tpl));
  end distancesToString;

  function parametersToString
    "helper function for debugging"
    input list<ComponentRef> parameters;
    output String str = List.toString(parameters, ComponentRef.toString);
  end parametersToString;

  function constraintsToString
    "helper function for debugging"
    input list<Expression> constraints;
    output String str = List.toString(constraints, Expression.toString);
  end constraintsToString;

  annotation(__OpenModelica_Interface="nbackend");
end NBResizable;

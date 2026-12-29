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

encapsulated package NBDifferentiate
"file:        NBDifferentiate.mo
 package:     NBDifferentiate
 description: This file contains the functions to differentiate equations and
              expressions symbolically.
"
public
  // OF imports
  import Absyn.Path;
  import AbsynUtil;

  // NF imports
  import Algorithm = NFAlgorithm;
  import Binding = NFBinding;
  import BuiltinFuncs = NFBuiltinFuncs;
  import Call = NFCall;
  import Class = NFClass;
  import Restriction = NFRestriction;
  import NFClassTree.ClassTree;
  import Component = NFComponent;
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import InstContext = NFInstContext;
  import NFInstNode.{InstNode, CachedData};
  import NFFunction.{Function, Slot};
  import FunctionDerivative = NFFunctionDerivative;
  import Operator = NFOperator;
  import Prefixes = NFPrefixes;
  import Sections = NFSections;
  import SimplifyExp = NFSimplifyExp;
  import Statement = NFStatement;
  import Subscript = NFSubscript;
  import Type = NFType;
  import NFPrefixes.Variability;
  import Variable = NFVariable;

  // Backend imports
  import NFBackendExtension.BackendInfo;
  import NBEquation;
  import NBEquation.{Equation, EquationAttributes, EquationPointer, IfEquationBody, WhenEquationBody, WhenStatement};
  import NBVariable.{StateOrder, VariablePointer};
  import BVariable = NBVariable;
  import Replacements = NBReplacements;
  import StrongComponent = NBStrongComponent;
  import Tearing = NBTearing;

  // Util imports
  import Array;
  import BackendUtil = NBBackendUtil;
  import Error;
  import StringUtil;
  import UnorderedMap;
  import Slice = NBSlice;

protected
  import NFFunction;
  import NFPrefixes;

public
  // ================================
  //        TYPES AND UNIONTYPES
  // ================================
  type DifferentiationType = enumeration(TIME, SIMPLE, FUNCTION, JACOBIAN);

  type AdjointTermList = list<Expression>;

  uniontype DifferentiationArguments
    record DIFFERENTIATION_ARGUMENTS
      ComponentRef diffCref                                     "The input will be differentiated w.r.t. this cref (only SIMPLE).";
      list<Pointer<Variable>> new_vars                          "contains all new variables that need to be added to the system";
      Option<UnorderedMap<ComponentRef, ComponentRef>> diff_map "seed and temporary cref map x --> $SEED.MATRIX.x, y --> $pDer.MATRIX.y. Can be used for any differentiation rules";
      Option<UnorderedMap<ComponentRef, StateOrder>> state_order "known time derivatives of states (only TIME)";
      list<NBEquation.Iterator> iterators                       "the surrounding for-loops (only TIME)";
      DifferentiationType diffType                              "Differentiation use case (time, simple, function, jacobian)";
      UnorderedMap<Path, Function> funcMap                      "Function tree containing all functions and their known derivatives";
      Boolean scalarized                                        "true if the variables are scalarized";
      Option<UnorderedMap<ComponentRef, list<Expression>>> adjoint_map  "map for accumulating adjoint gradients for component refs";
      Expression current_grad                                   "current gradient expression, used in reverse mode";
      Boolean collectAdjoints                                   "If false, skip writing into adjoint_map (used for LHS traversal in reverse/Jacobian).";
    end DIFFERENTIATION_ARGUMENTS;

    function default
      input DifferentiationType ty = DifferentiationType.TIME;
      input UnorderedMap<Path, Function> funcMap = UnorderedMap.new<Function>(AbsynUtil.pathHash, AbsynUtil.pathEqual);
      output DifferentiationArguments diffArgs = DIFFERENTIATION_ARGUMENTS(
        diffCref    = ComponentRef.EMPTY(),
        new_vars    = {},
        diff_map    = NONE(),
        state_order = NONE(),
        iterators   = {},
        diffType    = ty,
        funcMap     = funcMap,
        scalarized  = false,
        adjoint_map = NONE(),
        current_grad= Expression.EMPTY(Type.REAL()),
        collectAdjoints = false
      );
    end default;

    function simpleCref "Differentiate w.r.t. cref"
      input ComponentRef cref;
      input UnorderedMap<Path, Function> funcMap = UnorderedMap.new<Function>(AbsynUtil.pathHash, AbsynUtil.pathEqual);
      output DifferentiationArguments diffArgs = DIFFERENTIATION_ARGUMENTS(
        diffCref    = cref,
        new_vars    = {},
        diff_map    = NONE(),
        state_order = NONE(),
        iterators   = {},
        diffType    = DifferentiationType.SIMPLE,
        funcMap     = funcMap,
        scalarized  = false,
        adjoint_map = NONE(),
        current_grad = Expression.EMPTY(Type.REAL()),
        collectAdjoints = false
      );
    end simpleCref;

    function adjoint "Reverse mode Jacobian, collects the adjoints in adjoint_map"
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
      input UnorderedMap<Path, Function> funcMap;
      input Boolean scalarized;
      input UnorderedMap<ComponentRef, AdjointTermList> adjoint_map = UnorderedMap.new<AdjointTermList>(ComponentRef.hash, ComponentRef.isEqual, 16);
      input Expression current_grad = Expression.EMPTY(Type.REAL());
      output DifferentiationArguments diffArgs = DIFFERENTIATION_ARGUMENTS(
        diffCref    = ComponentRef.EMPTY(),
        new_vars    = {},
        diff_map    = SOME(diff_map),
        state_order = NONE(),
        iterators   = {},
        diffType    = DifferentiationType.JACOBIAN,
        funcMap     = funcMap,
        scalarized  = scalarized,
        adjoint_map = SOME(adjoint_map),
        current_grad = current_grad,
        collectAdjoints = true
      );
    end adjoint;

    function toString
      input DifferentiationArguments diffArgs;
      output String str = "[" + diffTypeStr(diffArgs.diffType) + "]";
    algorithm
      if diffArgs.diffType == DifferentiationType.SIMPLE then
        str := str + " " + ComponentRef.toString(diffArgs.diffCref);
      end if;
    end toString;

    function diffTypeStr
      input DifferentiationType diffType;
      output String str;
    algorithm
      str := match diffType
        case DifferentiationType.TIME       then "TIME";
        case DifferentiationType.SIMPLE     then "SIMPLE";
        case DifferentiationType.FUNCTION   then "FUNCTION";
        case DifferentiationType.JACOBIAN   then "JACOBIAN";
        else "FAIL";
      end match;
    end diffTypeStr;
  end DifferentiationArguments;

  // ================================
  //             FUNCTIONS
  // ================================

  function differentiateStrongComponentList
    "author: kabdelhak
    Differentiates a list of strong components."
    input output list<StrongComponent> comps;
    input output DifferentiationArguments diffArguments;
    input Pointer<Integer> idx;
    input String context;
    input String name;
  protected
    Pointer<DifferentiationArguments> diffArguments_ptr = Pointer.create(diffArguments);
  algorithm
    comps := List.map(comps, function differentiateStrongComponent(diffArguments_ptr = diffArguments_ptr, idx = idx, context = context, name = name));
    diffArguments := Pointer.access(diffArguments_ptr);
  end differentiateStrongComponentList;

  function differentiateStrongComponent
    input output StrongComponent comp;
    input Pointer<DifferentiationArguments> diffArguments_ptr;
    input Pointer<Integer> idx;
    input String context;
    input String name;
  algorithm
    comp := match comp
      local
        Pointer<Variable> new_var;
        Pointer<Equation> new_eqn;
        list<Slice<VariablePointer>> new_var_slices;
        ComponentRef new_cref;
        Slice<VariablePointer> new_var_slice;
        Slice<EquationPointer> new_eqn_slice;
        DifferentiationArguments diffArguments;
        Tearing strict;
        Option<Tearing> casual;
        Boolean linear;
        list<StrongComponent> new_slices;

      case StrongComponent.SINGLE_COMPONENT() algorithm
        new_var := differentiateVariablePointer(comp.var, diffArguments_ptr);
        new_eqn := differentiateEquationPointer(comp.eqn, diffArguments_ptr, name);
        Equation.createName(new_eqn, idx, context);
      then StrongComponent.SINGLE_COMPONENT(new_var, new_eqn, comp.status);

      case StrongComponent.MULTI_COMPONENT() algorithm
        new_var_slices := list(Slice.apply(var, function differentiateVariablePointer(diffArguments_ptr = diffArguments_ptr)) for var in comp.vars);
        new_eqn_slice := Slice.apply(comp.eqn, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = name));
        Equation.createName(Slice.getT(new_eqn_slice), idx = idx, context = context);
      then StrongComponent.MULTI_COMPONENT(new_var_slices, new_eqn_slice, comp.status);

      case StrongComponent.SLICED_COMPONENT() algorithm
        // Map the subscripted LHS cref without collecting into the adjoint_map if one exists
        (Expression.CREF(cref = new_cref), diffArguments) := differentiateComponentRefNoCollect(Expression.fromCref(comp.var_cref), Pointer.access(diffArguments_ptr));
        Pointer.update(diffArguments_ptr, diffArguments);
        new_var_slice := Slice.apply(comp.var, function differentiateVariablePointer(diffArguments_ptr = diffArguments_ptr));
        new_eqn_slice := Slice.apply(comp.eqn, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = name));
        Slice.applyMutable(new_eqn_slice, function Equation.createName(idx = idx, context = context));
      then StrongComponent.SLICED_COMPONENT(new_cref, new_var_slice, new_eqn_slice, comp.status);

      case StrongComponent.RESIZABLE_COMPONENT() algorithm
        (Expression.CREF(cref = new_cref), diffArguments) := differentiateComponentRef(Expression.fromCref(comp.var_cref), Pointer.access(diffArguments_ptr));
        Pointer.update(diffArguments_ptr, diffArguments);
        new_var_slice := Slice.apply(comp.var, function differentiateVariablePointer(diffArguments_ptr = diffArguments_ptr));
        new_eqn_slice := Slice.apply(comp.eqn, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = name));
        Slice.applyMutable(new_eqn_slice, function Equation.createName(idx = idx, context = context));
      then StrongComponent.RESIZABLE_COMPONENT(new_cref, new_var_slice, new_eqn_slice, comp.order, comp.status);

      case StrongComponent.GENERIC_COMPONENT() algorithm
        (Expression.CREF(cref = new_cref), diffArguments) := differentiateComponentRef(Expression.fromCref(comp.var_cref), Pointer.access(diffArguments_ptr));
        Pointer.update(diffArguments_ptr, diffArguments);
        new_var_slice := Slice.apply(comp.var, function differentiateVariablePointer(diffArguments_ptr = diffArguments_ptr));
        new_eqn_slice := Slice.apply(comp.eqn, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = name));
        Slice.applyMutable(new_eqn_slice, function Equation.createName(idx = idx, context = context));
      then StrongComponent.GENERIC_COMPONENT(new_cref, new_var_slice, new_eqn_slice);

      case StrongComponent.ALGEBRAIC_LOOP() algorithm
        strict := differentiateTearing(comp.strict, diffArguments_ptr, idx, context, name);
        casual := Util.applyOption(comp.casual, function differentiateTearing(diffArguments_ptr=diffArguments_ptr, idx=idx, context=context, name=name));
        // if we differentiate for jacobian, the algebraic loops will always be linear
        linear := match Pointer.access(diffArguments_ptr) case DIFFERENTIATION_ARGUMENTS(diffType = NBDifferentiate.DifferentiationType.JACOBIAN) then true; else comp.linear; end match;
      then StrongComponent.ALGEBRAIC_LOOP(-1, strict, casual, linear, false, comp.homotopy, comp.status, comp.implicitlyCreated);

      case StrongComponent.ENTWINED_COMPONENT() algorithm
        new_slices := list(differentiateStrongComponent(slice, diffArguments_ptr, idx, context, name) for slice in comp.entwined_slices);
      then StrongComponent.ENTWINED_COMPONENT(new_slices, comp.call_order, comp.periodic_order);

      case StrongComponent.ALIAS() then differentiateStrongComponent(comp.original, diffArguments_ptr, idx, context, name);

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " not implemented for unknown strong component:\n" + StrongComponent.toString(comp)});
      then fail();
    end match;
  end differentiateStrongComponent;

  function differentiateTearing
    input Tearing tearing;
    input Pointer<DifferentiationArguments> diffArguments_ptr;
    input Pointer<Integer> idx;
    input String context;
    input String name;
    output Tearing diff_tearing;
  protected
    list<Slice<VariablePointer>> ite_vars;
    list<Slice<EquationPointer>> res_eqns;
    array<StrongComponent> inner_eqns;
    DifferentiationArguments diffArguments;
  algorithm
    ite_vars := list(Slice.apply(var, function differentiateVariablePointer(diffArguments_ptr = diffArguments_ptr)) for var in tearing.iteration_vars);
    res_eqns := list(Slice.apply(eqn, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = name)) for eqn in tearing.residual_eqns);
    // Only differentiate continuous inner equations; discrete ones contribute zero to the Jacobian.
    inner_eqns := Array.mapNoCopy(Array.filter(tearing.innerEquations, StrongComponent.isDiscrete), function differentiateStrongComponent(diffArguments_ptr = diffArguments_ptr, idx = idx, context = context, name = name));

    // the original Jacobian is the system matrix of the differentiated linear loop
    diffArguments := Pointer.access(diffArguments_ptr);
    diff_tearing := Tearing.TEARING_SET(ite_vars, res_eqns, inner_eqns,
    if diffArguments.diffType == DifferentiationType.JACOBIAN then tearing.jac else NONE());
  end differentiateTearing;

  function differentiateEquationPointerList
    "author: kabdelhak
    Differentiates a list of equations wrapped in pointers."
    input output list<Pointer<Equation>> equations;
    input output DifferentiationArguments diffArguments;
    input Pointer<Integer> idx;
    input String context;
    input String name;
  protected
    Pointer<DifferentiationArguments> diffArguments_ptr = Pointer.create(diffArguments);
  algorithm
    equations := List.map(equations, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = name));
    for eqn in equations loop
      Equation.createName(eqn, idx, context);
    end for;
    diffArguments := Pointer.access(diffArguments_ptr);
  end differentiateEquationPointerList;

  function differentiateEquationPointer
    input Pointer<Equation> eq_ptr;
    input Pointer<DifferentiationArguments> diffArguments_ptr;
    input String name = "";
    output Pointer<Equation> derivative_ptr;
  protected
    Equation eq, diffedEq;
    DifferentiationArguments old_diffArguments, new_diffArguments;
  algorithm
    eq := Pointer.access(eq_ptr);
    old_diffArguments := Pointer.access(diffArguments_ptr);

    derivative_ptr := match Equation.getAttributes(eq)

      // we differentiate w.r.t time and there already is a derivative saved
      case EquationAttributes.EQUATION_ATTRIBUTES(derivative = SOME(derivative_ptr))
        guard(old_diffArguments.diffType == DifferentiationType.TIME)
      then derivative_ptr;

      // else differentiate the equation
      else algorithm
        (diffedEq, new_diffArguments) := differentiateEquation(eq, old_diffArguments, name);
        derivative_ptr := Pointer.create(diffedEq);
        // save the derivative if we derive w.r.t. time
        if new_diffArguments.diffType == DifferentiationType.TIME then
          Pointer.update(eq_ptr, Equation.setDerivative(eq, derivative_ptr));
        end if;
        if not referenceEq(new_diffArguments, old_diffArguments) then
          Pointer.update(diffArguments_ptr, new_diffArguments);
        end if;
      then derivative_ptr;
    end match;
  end differentiateEquationPointer;

  function differentiateEquation
    input output Equation eq;
    input output DifferentiationArguments diffArguments;
    input String name = "";
  algorithm
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) and not stringEqual(name, "") then
      print("### debugDifferentiation | " + name + " ###\n");
      print("[BEFORE] " + Equation.toString(eq) + "\n");
    end if;
    (eq, diffArguments) := match eq
      local
        Expression lhs, rhs;
        list<Equation> forBody = {};
        IfEquationBody ifBody;
        WhenEquationBody whenBody;
        Pointer<DifferentiationArguments> diffArguments_ptr;
        EquationAttributes attr;
        Algorithm alg;

      // ToDo: Element source stuff (see old backend)
      case Equation.SCALAR_EQUATION() algorithm
        (lhs, diffArguments) := differentiateExpressionNoCollect(eq.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(eq.rhs, diffArguments);
        attr := differentiateEquationAttributes(eq.attr, diffArguments);
      then (Equation.SCALAR_EQUATION(eq.ty, lhs, rhs, eq.source, attr), diffArguments);

      case Equation.ARRAY_EQUATION() algorithm
        (lhs, diffArguments) := differentiateExpressionNoCollect(eq.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(eq.rhs, diffArguments);
        attr := differentiateEquationAttributes(eq.attr, diffArguments);
      then (Equation.ARRAY_EQUATION(eq.ty, lhs, rhs, eq.source, attr, eq.recordSize), diffArguments);

      case Equation.RECORD_EQUATION() algorithm
        (lhs, diffArguments) := differentiateExpressionNoCollect(eq.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(eq.rhs, diffArguments);
        attr := differentiateEquationAttributes(eq.attr, diffArguments);
      then (Equation.RECORD_EQUATION(eq.ty, lhs, rhs, eq.source, attr, eq.recordSize), diffArguments);

      case Equation.IF_EQUATION() algorithm
        (ifBody, diffArguments_ptr) := differentiateIfEquationBody(eq.body, Pointer.create(diffArguments));
        attr := differentiateEquationAttributes(eq.attr, diffArguments);
      then (Equation.IF_EQUATION(eq.size, ifBody, eq.source, attr), Pointer.access(diffArguments_ptr));

      case Equation.FOR_EQUATION() algorithm
        diffArguments.iterators := eq.iter :: diffArguments.iterators;
        for body_eqn in eq.body loop
          (body_eqn, diffArguments) := differentiateEquation(body_eqn, diffArguments);
          forBody := body_eqn :: forBody;
        end for;
        diffArguments.iterators := listRest(diffArguments.iterators);
        attr := differentiateEquationAttributes(eq.attr, diffArguments);
      then (Equation.FOR_EQUATION(eq.size,
                                  eq.iter,
                                  listReverse(forBody),
                                  eq.source,
                                  attr),
            diffArguments);

      case Equation.WHEN_EQUATION() algorithm
        (whenBody, diffArguments) := differentiateWhenEquationBody(eq.body, diffArguments);
        attr := differentiateEquationAttributes(eq.attr, diffArguments);
      then (Equation.WHEN_EQUATION(eq.size, whenBody, eq.source, attr), diffArguments);

      case Equation.ALGORITHM() algorithm
        (alg, diffArguments) := differentiateAlgorithm(eq.alg, diffArguments); // may need differentiateAlgorithmAdjoint
      then (Equation.ALGORITHM(eq.size, alg, eq.source, eq.expand, eq.attr), diffArguments);

      else algorithm
        // maybe add failtrace here and allow failing
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Equation.toString(eq)});
      then fail();

    end match;

/* ToDo
    record AUX_EQUATION
      "Auxiliary equations are generated when auxiliary variables are generated
      that are known to always be solved in this specific equation. E.G. $CSE
      The variable binding contains the equation, but this equation is also
      allowed to have a body for special cases."
      Pointer<Variable> auxiliary     "Corresponding auxiliary variable";
      Option<Equation> body           "Optional body equation"; // -> Expression
    end AUX_EQUATION;

    record DUMMY_EQUATION
    end DUMMY_EQUATION;

  */
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) and not stringEqual(name, "") then
      eq := Equation.simplify(eq, name, "\t");
      print("[AFTER ] " + Equation.toString(eq) + "\n\n");
    else
      eq := Equation.simplify(eq, name);
    end if;
  end differentiateEquation;

  function differentiateEquationAdjoint
    "Adjoint-mode equation differentiation.
     Given an equation and a DifferentiationArguments with a fresh adjoint_map,
     populates the map via reverse-mode differentiation of the RHS, then emits
     accumulation statements (v := v + sum(M[v])) and a seed reset (seed := 0).
     Returns the list of adjoint statements and updated diffArguments."
    input Equation eq;
    input output DifferentiationArguments diffArguments;
    output list<Statement> adjointStatements;
  algorithm
    (diffArguments, adjointStatements) := match eq

      local
        list<Statement> stmts;

        // For-equation locals
        list<Statement> bodyStmts, allStmts;

        // If-equation locals
        list<tuple<Expression, list<Statement>>> ifBranches;
        Option<list<tuple<Expression, list<Statement>>>> elseIfBranches;

        // For-equation iterator locals
        list<ComponentRef> iterNames;
        list<Expression> iterRanges;
        list<Option<NBEquation.Iterator>> iterMaps;
        ComponentRef iterName;
        Expression iterRange;
        Option<NBEquation.Iterator> iterMap;
        list<tuple<ComponentRef, array<Expression>>> sub_iters_stmt;
        NBEquation.Iterator revIter;
        ComponentRef iter_name;
        array<Expression> iter_elems;

      case Equation.SCALAR_EQUATION() then differentiateAssignmentAdjoint(eq.lhs, eq.rhs, false, diffArguments);
      case Equation.ARRAY_EQUATION()  then differentiateAssignmentAdjoint(eq.lhs, eq.rhs, true, diffArguments);
      case Equation.RECORD_EQUATION() then differentiateAssignmentAdjoint(eq.lhs, eq.rhs, false, diffArguments);

      // ===================== IF_EQUATION =====================
      case Equation.IF_EQUATION() algorithm
        (diffArguments, ifBranches, elseIfBranches) := differentiateIfEquationBodyAdjoint(eq.body, diffArguments);

        // Wrap into a single IF statement
        stmts := {Statement.IF(ifBranches, DAE.emptyElementSource)};
      then (diffArguments, stmts);

      // ===================== FOR_EQUATION =====================
      case Equation.FOR_EQUATION() algorithm
        stmts := {};
        for bodyEqn in eq.body loop
          (diffArguments, bodyStmts) := differentiateEquationAdjoint(bodyEqn, diffArguments);
          stmts := listAppend(bodyStmts, stmts);
        end for;

        // Wrap in nested FOR statement with reversed iterator range
        revIter := reverseEquationIterator(eq.iter);
        (iterNames, iterRanges, iterMaps) := NBEquation.Iterator.getFrames(revIter);
        for tpl in listReverse(List.zip3(iterNames, iterRanges, iterMaps)) loop
          (iterName, iterRange, iterMap) := tpl;
          sub_iters_stmt := match iterMap
            case SOME(NBEquation.Iterator.SINGLE(name = iter_name, range = Expression.ARRAY(elements = iter_elems), map = NONE()))
              then {(iter_name, iter_elems)};
            else {};
          end match;
          stmts := {Statement.FOR(
            ComponentRef.node(iterName),
            SOME(iterRange),
            stmts,
            Statement.ForType.NORMAL(),
            DAE.emptyElementSource,
            sub_iters_stmt
          )};
        end for;
      then (diffArguments, stmts);

      // ===================== ALGORITHM =====================
      case Equation.ALGORITHM() algorithm
        allStmts := {};
        for s in eq.alg.statements loop
          (diffArguments, bodyStmts) := differentiateStatementAdjoint(s, diffArguments);
          for bs in bodyStmts loop
            allStmts := bs :: allStmts;
          end for;
        end for;
        stmts := allStmts;
      then (diffArguments, stmts);

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Equation.toString(eq)});
      then fail();
    end match;
  end differentiateEquationAdjoint;

  function differentiateAssignmentAdjoint
    "Adjoint of lhs = rhs: the seed of lhs is propagated through rhs and accumulated."
    input Expression lhs;
    input Expression rhs;
    input Boolean isArray;
    input output DifferentiationArguments diffArguments;
    output list<Statement> stmts = {};
  protected
    UnorderedMap<ComponentRef, ComponentRef> dm;
    ComponentRef lhsCref, seedCref;
  algorithm
    SOME(dm) := diffArguments.diff_map;
    lhsCref := Expression.toCref(lhs);
    if ComponentRef.isEmpty(lhsCref) or not UnorderedMap.contains(ComponentRef.stripSubscriptsAll(lhsCref), dm) then
      return;
    end if;
    // diff_map[base] may store a subscripted element seed (partial-slice NLS),
    // the subscripts of lhs go onto the unsubscripted seed
    seedCref := UnorderedMap.getOrFail(ComponentRef.stripSubscriptsAll(lhsCref), dm);
    if isArray then
      diffArguments.current_grad := Expression.applySubscripts(ComponentRef.subscriptsAllFlat(lhsCref),
        Expression.fromCref(ComponentRef.stripSubscriptsAll(seedCref)), true);
    elseif not diffArguments.scalarized then
      diffArguments.current_grad := Expression.fromCref(ComponentRef.copySubscripts(lhsCref, ComponentRef.stripSubscriptsAll(seedCref)));
    else
      diffArguments.current_grad := Expression.fromCref(seedCref);
    end if;
    diffArguments.collectAdjoints := true;
    (_, diffArguments) := differentiateExpression(rhs, diffArguments);
    (diffArguments, stmts) := makeAdjointAccumulationStatements(diffArguments);
  end differentiateAssignmentAdjoint;

  function differentiateStatementAdjoint
    "Adjoint-mode statement differentiation.
     Given a statement and DifferentiationArguments with a fresh adjoint_map,
     returns adjoint statements and updated diffArguments."
    input Statement stmt;
    input output DifferentiationArguments diffArguments;
    output list<Statement> adjointStatements;
  algorithm
    (diffArguments, adjointStatements) := match stmt
      local
        Expression lhs;
        ComponentRef lhsCref;
        list<Statement> stmts, bodyStmts, allStmts;
        list<tuple<Expression, list<Statement>>> adjBranches;
        Expression cond;

      // Real assignment statement
      case Statement.ASSIGNMENT() guard(Type.isReal(Type.arrayElementType(Expression.typeOf(stmt.lhs)))) algorithm
        // Differentiate the LHS to get seed variable cref without collecting into the adjoint_map (avoid duplicates)
        (lhs, diffArguments) := differentiateExpressionNoCollect(stmt.lhs, diffArguments);
        lhsCref := match lhs
          case Expression.CREF() then lhs.cref;
          else ComponentRef.EMPTY();
        end match;

        if not ComponentRef.isEmpty(lhsCref) then
          // Set seed to the differentiated LHS variable
          diffArguments.current_grad := lhs;
          diffArguments.collectAdjoints := true;

          // Differentiate RHS to accumulate into adjoint_map
          (_, diffArguments) := differentiateExpression(stmt.rhs, diffArguments);

          // Emit accumulation statements
          (diffArguments, stmts) := makeAdjointAccumulationStatements(diffArguments);
        else
          stmts := {};
        end if;
      then (diffArguments, stmts);

      // FOR statement
      case Statement.FOR() algorithm
        allStmts := {};
        for s in stmt.body loop
          (diffArguments, bodyStmts) := differentiateStatementAdjoint(s, diffArguments);
          for bs in bodyStmts loop
            allStmts := bs :: allStmts;
          end for;
        end for;
        stmts := {Statement.FOR(
          stmt.iterator,
          reverseForRange(stmt.range),
          allStmts,
          stmt.forType,
          stmt.source,
          stmt.sub_iters
        )};
      then (diffArguments, stmts);

      // IF statement
      case Statement.IF() algorithm
        adjBranches := {};
        for branch in stmt.branches loop
          (cond, bodyStmts) := branch;
          allStmts := {};
          for s in bodyStmts loop
            (diffArguments, stmts) := differentiateStatementAdjoint(s, diffArguments);
            for bs in stmts loop
              allStmts := bs :: allStmts;
            end for;
          end for;
          adjBranches := (cond, allStmts) :: adjBranches;
        end for;
        stmts := {Statement.IF(listReverse(adjBranches), stmt.source)};
      then (diffArguments, stmts);

      // Non-Real assignments pass through unchanged
      case Statement.ASSIGNMENT() then (diffArguments, {stmt});

      else (diffArguments, {stmt});
    end match;
  end differentiateStatementAdjoint;

  function differentiateIfEquationBodyAdjoint
    "Adjoint-mode differentiation of an IfEquationBody.
     Returns branches as (condition, adjointStatements) tuples and optional else branches."
    input IfEquationBody body;
    input output DifferentiationArguments diffArguments;
    output list<tuple<Expression, list<Statement>>> branches;
    output Option<list<tuple<Expression, list<Statement>>>> elseIfBranches;
  protected
    list<Statement> allStmts, bodyStmts;
    Equation bodyEqn;
    IfEquationBody elseBody;
    list<tuple<Expression, list<Statement>>> elseBranches;
    Option<list<tuple<Expression, list<Statement>>>> nestedElse;
  algorithm
    // Process then-equations in LIFO order
    allStmts := {};
    for eqPtr in body.then_eqns loop
      bodyEqn := Pointer.access(eqPtr);
      (diffArguments, bodyStmts) := differentiateEquationAdjoint(bodyEqn, diffArguments);
      for s in bodyStmts loop
        allStmts := s :: allStmts;
      end for;
    end for;
    // allStmts is in LIFO order

    branches := {(body.condition, allStmts)};

    // Recurse into else-if
    if isSome(body.else_if) then
      SOME(elseBody) := body.else_if;
      (diffArguments, elseBranches, nestedElse) := differentiateIfEquationBodyAdjoint(elseBody, diffArguments);
      // Flatten: append elseBranches and nestedElse
      for b in elseBranches loop
        branches := b :: branches;
      end for;
      elseIfBranches := nestedElse;
    else
      elseIfBranches := NONE();
    end if;
    branches := listReverse(branches);
  end differentiateIfEquationBodyAdjoint;

  function makeAdjointAccumulationStatements
    "Read the adjoint_map and generate accumulation statements:
     For each key v in the map with entries [(_, e1), (_, e2), ...]:
       v := v + e1 + e2 + ...
     Clears the adjoint_map after reading."
    input output DifferentiationArguments diffArguments;
    output list<Statement> stmts;
  protected
    UnorderedMap<ComponentRef, list<Expression>> amap;
    list<ComponentRef> keys;
    list<Expression> taggedTerms;
    Expression accRhs;
    Type vty;
    NFOperator.SizeClassification sc;
    Operator addOp;
    ComponentRef key;
  algorithm
    stmts := {};
    // Only generate accumulation statements if there is an adjoint_map
    if isSome(diffArguments.adjoint_map) then
      SOME(amap) := diffArguments.adjoint_map;
      keys := UnorderedMap.keyList(amap);
      // the keys in the adjoint_map are the variables we need to accumulate into; the values are the terms to accumulate
      for key in keys loop
        // each adjoint term is a tuple of (original variable cref, differentiated expression); we only need the expression for accumulation
        // TODO: and could probably/surely remove the original variable cref from the map entirely
        taggedTerms := UnorderedMap.getOrFail(key, amap);
        if not listEmpty(taggedTerms) then
          // Build RHS: key + sum(terms)
          // TODO: Turn this into a single multary construction
          // Use subscripted type so indexed crefs in FOR bodies become scalar assignments.
          vty := ComponentRef.getSubscriptedType(key, true);
          sc := sizeClassificationFromType(vty);
          addOp := Operator.fromClassification((NFOperator.MathClassification.ADDITION, sc), vty);
          // First sum the terms if there are more than one; if only one term, use it directly
          if List.hasOneElement(taggedTerms) then
            accRhs := listHead(taggedTerms);
          else
            accRhs := SimplifyExp.simplify(Expression.MULTARY(taggedTerms, {}, addOp));
          end if;

          // Basic accumulation only: v := v + sum(terms)
          accRhs := SimplifyExp.simplify(Expression.MULTARY({Expression.fromCref(key), accRhs}, {}, addOp));
          accRhs := Expression.map(accRhs, Expression.repairOperator);
          // Emit accumulation statement because we put this into an algorithm body
          stmts := Statement.ASSIGNMENT(
            Expression.fromCref(key),
            accRhs,
            vty,
            DAE.emptyElementSource
          ) :: stmts;
        end if;
      end for;

      // Clear the adjoint_map for next use
      UnorderedMap.clear(amap);
      diffArguments.adjoint_map := SOME(amap);
    end if;
  end makeAdjointAccumulationStatements;

  function differentiateIfEquationBody
    input output IfEquationBody body;
    input output Pointer<DifferentiationArguments> diffArguments_ptr;
  protected
    list<Pointer<Equation>> then_eqns;
    IfEquationBody else_if;
  algorithm
    // ToDo: this is a little ugly
    // 1. why are the then_eqns Pointers? no need for that
    // 2. we could just traverse it regularly without creating a pointer for diffArguments
    then_eqns := List.map(body.then_eqns, function differentiateEquationPointer(diffArguments_ptr = diffArguments_ptr, name = ""));
    if isSome(body.else_if) then
      (else_if, diffArguments_ptr) := differentiateIfEquationBody(Util.getOption(body.else_if), diffArguments_ptr);
      body := IfEquationBody.IF_EQUATION_BODY(body.condition, then_eqns, SOME(else_if));
    else
      body := IfEquationBody.IF_EQUATION_BODY(body.condition, then_eqns, NONE());
    end if;
  end differentiateIfEquationBody;

  function differentiateWhenEquationBody
    input output WhenEquationBody body;
    input output DifferentiationArguments diffArguments;
  protected
    list<WhenStatement> when_stmts;
    WhenEquationBody else_when;
  algorithm
    (when_stmts, diffArguments) := List.mapFold(body.when_stmts, function differentiateWhenStatement(), diffArguments);
    if isSome(body.else_when) then
      (else_when, diffArguments) := differentiateWhenEquationBody(Util.getOption(body.else_when), diffArguments);
      body := WhenEquationBody.WHEN_EQUATION_BODY(body.condition, when_stmts, SOME(else_when));
    else
      body := WhenEquationBody.WHEN_EQUATION_BODY(body.condition, when_stmts, NONE());
    end if;
  end differentiateWhenEquationBody;

  function differentiateWhenStatement
    input output WhenStatement stmt;
    input output DifferentiationArguments diffArguments;
  algorithm
    (stmt, diffArguments) := match stmt
      local
        Expression lhs, rhs;
      // Only differentiate assignments
      case WhenStatement.ASSIGN() algorithm
        (lhs, diffArguments) := differentiateExpression(stmt.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(stmt.rhs, diffArguments);
      then (WhenStatement.ASSIGN(lhs, rhs, stmt.source), diffArguments);
      else (stmt, diffArguments);
    end match;
  end differentiateWhenStatement;

  function differentiateExpressionDump
    "wrapper function for differentiation to allow dumping before and afterwards"
    input output Expression exp;
    input output DifferentiationArguments diffArguments;
    input String name = "";
    input String indent = "";
  algorithm
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      print(indent + "### debugDifferentiation | " + name + " ###\n");
      print(indent + "[BEFORE] " + Expression.toString(exp) + "\n");
      (exp, diffArguments) := differentiateExpression(exp, diffArguments);
      print(indent + "[AFTER ] " + Expression.toString(exp) + "\n\n");
    else
      (exp, diffArguments) := differentiateExpression(exp, diffArguments);
    end if;
  end differentiateExpressionDump;

  function differentiateExpression
    input output Expression exp;
    input output DifferentiationArguments diffArguments;
  algorithm
    (exp, diffArguments) := match exp
      local
        Expression elem1, elem2, current_grad, gradTrue, gradFalse;
        list<Expression> new_elements = {};
        list<list<Expression>> new_matrix_elements = {};
        array<Expression> arr;
        ComponentRef d_fn;
        Boolean isReverse = isSome(diffArguments.adjoint_map);

      // differentiation of constant expressions results in zero
      case Expression.INTEGER()   then (Expression.INTEGER(0), diffArguments);
      case Expression.REAL()      then (Expression.REAL(0.0), diffArguments);
      // leave boolean and string expressions as is
      case Expression.STRING()    then (exp, diffArguments);
      case Expression.BOOLEAN()   then (exp, diffArguments);

      // differentiate cref
      case Expression.CREF() then differentiateComponentRef(exp, diffArguments);

      // [a, b, c, ...]' = [a', b', c', ...]
      case Expression.ARRAY() algorithm
        (arr, diffArguments) := Array.mapFold(exp.elements, differentiateExpression, diffArguments);
        exp.elements := arr;
      then (exp, diffArguments);

      // |a, b, c|'   |a', b', c'|
      // |d, e, f|  = |d', e', f'|
      // |g, h, i|    |g', h', i'|
      case Expression.MATRIX() algorithm
        for element_lst in exp.elements loop
          new_elements := {};
          for element in element_lst loop
            (element, diffArguments) := differentiateExpression(element, diffArguments);
            new_elements := element :: new_elements;
          end for;
          new_matrix_elements := listReverse(new_elements) :: new_matrix_elements;
        end for;
      then (Expression.MATRIX(listReverse(new_matrix_elements)), diffArguments);

      // (a, b, c, ...)' = (a', b', c', ...)
      case Expression.TUPLE() algorithm
        for element in exp.elements loop
          (element, diffArguments) := differentiateExpression(element, diffArguments);
          new_elements := element :: new_elements;
        end for;
      then (Expression.TUPLE(exp.ty, listReverse(new_elements)), diffArguments);

      // REC(a, b, c, ...)' = REC(a', b', c', ...)
      case Expression.RECORD() algorithm
        for element in exp.elements loop
          if Type.isString(Expression.typeOf(element)) or Type.isEnumeration(Expression.typeOf(element)) then
            element := makeZero(Expression.typeOf(element));
          else
            (element, diffArguments) := differentiateExpression(element, diffArguments);
          end if;
          new_elements := element :: new_elements;
        end for;
      then (Expression.RECORD(exp.path, exp.ty, listReverse(new_elements)), diffArguments);

      // e.g. (f(x))' = f'(x) * x' (more rules in differentiateCall)
      case Expression.CALL() then differentiateCall(exp, diffArguments);

      // Forward: (if c then a else b)' = if c then a' else b'
      // Reverse: upstream G is only sent to taken branch:
      //   grad_a = if c then G else 0
      //   grad_b = if c then 0 else G
      // Then recurse with those masked gradients.
      case Expression.IF() algorithm
        if isReverse then
          // Keep original upstream
          current_grad := diffArguments.current_grad;

          // Masked gradients
          gradTrue  := Expression.IF(Expression.typeOf(current_grad), exp.condition, current_grad, Expression.makeZero(Expression.typeOf(current_grad)));
          gradFalse := Expression.IF(Expression.typeOf(current_grad), exp.condition, Expression.makeZero(Expression.typeOf(current_grad)), current_grad);

          // Recurse true branch
          diffArguments.current_grad := gradTrue;
          (elem1, diffArguments) := differentiateExpression(exp.trueBranch, diffArguments);

          // Recurse false branch
          diffArguments.current_grad := gradFalse;
          (elem2, diffArguments) := differentiateExpression(exp.falseBranch, diffArguments);

          // Restore upstream
          diffArguments.current_grad := current_grad;
        else
          (elem1, diffArguments) := differentiateExpression(exp.trueBranch, diffArguments);
          (elem2, diffArguments) := differentiateExpression(exp.falseBranch, diffArguments);
        end if;
      then (Expression.IF(exp.ty, exp.condition, elem1, elem2), diffArguments);

      // e.g. (fg)' = fg' + f'g (more rules in differentiateBinary)
      case Expression.BINARY() then differentiateBinary(exp, diffArguments);

      // e.g. (fgh)' = f'gh + fg'h + fgh' (more rules in differentiateMultary)
      case Expression.MULTARY() then differentiateMultary(exp, diffArguments);

      // (-x)' = -(x')
      case Expression.UNARY() algorithm
        if isReverse then
          current_grad := diffArguments.current_grad;

          // apply same unary operator to current_grad
          diffArguments.current_grad := Expression.UNARY(exp.operator, current_grad);
          (elem1, diffArguments) := differentiateExpression(exp.exp, diffArguments);

          diffArguments.current_grad := current_grad;
        else
          (elem1, diffArguments) := differentiateExpression(exp.exp, diffArguments);
        end if;
      then (Expression.UNARY(exp.operator, elem1), diffArguments);

      case Expression.LET() then differentiateExpression(Expression.expandLets(exp), diffArguments);

      // ((Real) x)' = (Real) x'
      case Expression.CAST() algorithm
        (elem1, diffArguments) := differentiateExpression(exp.exp, diffArguments);
      then (Expression.CAST(exp.ty, elem1), diffArguments);

      // BOX(x)' = BOX(x')
      case Expression.BOX() algorithm
        (elem1, diffArguments) := differentiateExpression(exp.exp, diffArguments);
      then (Expression.BOX(elem1), diffArguments);

      // UNBOX(x)' = UNBOX(x')
      case Expression.UNBOX() algorithm
        (elem1, diffArguments) := differentiateExpression(exp.exp, diffArguments);
      then (Expression.UNBOX(elem1, exp.ty), diffArguments);

      // (x(1))' = x'(1)
      case Expression.SUBSCRIPTED_EXP() algorithm
        (elem1, diffArguments) := differentiateExpression(exp.exp, diffArguments);
      then (Expression.SUBSCRIPTED_EXP(elem1, exp.subscripts, exp.ty, exp.split), diffArguments);

      // (..., a_i,...)' = (..., a'_i, ...)
      case Expression.TUPLE_ELEMENT() algorithm
        (elem1, diffArguments) := differentiateExpression(exp.tupleExp, diffArguments);
      then (Expression.tupleElement(elem1, exp.index), diffArguments);

      // REC(i, ...)' = REC(i', ...)
      case Expression.RECORD_ELEMENT() algorithm
        // check if differentiating for simple cref and if it contains it
        if diffArguments.diffType == DifferentiationType.SIMPLE and not Expression.containsCref(exp.recordExp, diffArguments.diffCref) then
          elem1 := Expression.makeZero(Expression.typeOf(exp));
        else
          (elem1, diffArguments) := differentiateExpression(exp.recordExp, diffArguments);
          elem1 := Expression.RECORD_ELEMENT(elem1, exp.index, exp.fieldName, exp.ty);
        end if;
      then (elem1, diffArguments);

      // differentiate a passed function pointer
      case Expression.PARTIAL_FUNCTION_APPLICATION() algorithm
        d_fn := BVariable.makeFDerVar(exp.fn);
        for element in exp.args loop
          (element, diffArguments) := differentiateExpression(element, diffArguments);
          new_elements := element :: new_elements;
        end for;
      then (Expression.PARTIAL_FUNCTION_APPLICATION(d_fn, listAppend(exp.args, listReverse(new_elements)),
        listAppend(exp.argNames, list(BackendUtil.makeFDerString(name) for name in exp.argNames)), exp.ty), diffArguments);

      // Binary expressions, conditions and placeholders are not differentiated and left as they are
      case Expression.LBINARY()       then (exp, diffArguments);
      case Expression.LUNARY()        then (exp, diffArguments);
      case Expression.RELATION()      then (exp, diffArguments);
      case Expression.SIZE()          then (exp, diffArguments);
      case Expression.RANGE()         then (exp, diffArguments);
      case Expression.END()           then (exp, diffArguments);
      case Expression.EMPTY()         then (exp, diffArguments);
      case Expression.ENUM_LITERAL()  then (exp, diffArguments);
      case Expression.TYPENAME()      then (exp, diffArguments);

      else algorithm
        // maybe add failtrace here and allow failing
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
      then fail();
    end match;
  end differentiateExpression;

  function differentiateExpressionNoCollect
    input output Expression expr;
    input output DifferentiationArguments diffArguments;
  protected
    Boolean oldCollect;
  algorithm
    if isSome(diffArguments.adjoint_map) then
      oldCollect := diffArguments.collectAdjoints;
      diffArguments.collectAdjoints := false;
      (expr, diffArguments) := differentiateExpression(expr, diffArguments);
      diffArguments.collectAdjoints := oldCollect;
    else
      (expr, diffArguments) := differentiateExpression(expr, diffArguments);
    end if;
  end differentiateExpressionNoCollect;

  function differentiateComponentRef
    input output Expression exp "Has to be Expression.CREF()";
    input output DifferentiationArguments diffArguments;
  protected
    Pointer<Variable> var_ptr, der_ptr;
    ComponentRef derCref, strippedCref;
  algorithm
    // extract var pointer first to have following code more readable
    var_ptr := match exp
      // function body expressions, empty and wild crefs are not lowered (maybe do it?)
      case _ guard(diffArguments.diffType == DifferentiationType.FUNCTION) then Pointer.create(NBVariable.DUMMY_VARIABLE);
      case Expression.CREF(cref = ComponentRef.EMPTY()) then Pointer.create(NBVariable.DUMMY_VARIABLE);
      case Expression.CREF(cref = ComponentRef.WILD())  then Pointer.create(NBVariable.DUMMY_VARIABLE);
      // iterators of array constructors and reductions are not lowered
      case Expression.CREF() guard(isUnloweredIterator(exp.cref)) then Pointer.create(NBVariable.DUMMY_VARIABLE);
      case Expression.CREF() then BVariable.getVarPointer(exp.cref, sourceInfo());
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
      then fail();
    end match;

    // Debug entry summary
    if Flags.isSet(Flags.DEBUG_ADJOINT) then
      dbg("[dCREF] exp=" + Expression.toString(exp)
          + " | diffType=" + DifferentiationArguments.diffTypeStr(diffArguments.diffType)
          + " | scalarized=" + boolString(diffArguments.scalarized)
          + " | collectAdjoints=" + boolString(diffArguments.collectAdjoints));
    end if;
    if isSome(diffArguments.adjoint_map) then
      if Flags.isSet(Flags.DEBUG_ADJOINT) then
        dbg("[dCREF] current_grad=" + Expression.toString(diffArguments.current_grad));
      end if;
    end if;

    (exp, diffArguments) := match (exp, diffArguments.diffType, diffArguments.diff_map)
      local
        Expression res;
        UnorderedMap<ComponentRef,ComponentRef> diff_map;
        UnorderedMap<ComponentRef, StateOrder> state_order;
        list<Subscript> expCrefSubscripts;
        ComponentRef adjointKey;
        list<ComponentRef> elem_crefs;
        list<Expression> elem_exps;
        Expression elem_res;
        Boolean hasSetSub;
      // -------------------------------------
      //    EMPTY and WILD crefs do nothing
      // -------------------------------------
      case (Expression.CREF(cref = ComponentRef.EMPTY()), _, _) then (exp, diffArguments);
      case (Expression.CREF(cref = ComponentRef.WILD()), _, _)  then (exp, diffArguments);

      // iterators, e.g. i in {f(i) for i in 1:n}, have a zero derivative,
      // except for D(i)/di => 1 (handled by the SIMPLE rule below).
      case (Expression.CREF(), _, _)
        guard(ComponentRef.isIterator(exp.cref) and not (diffArguments.diffType == DifferentiationType.SIMPLE
          and ComponentRef.isEqual(exp.cref, diffArguments.diffCref)))
      then (makeZero(exp.ty), diffArguments);

      // -------------------------------------
      //    Special rules for Type: FUNCTION
      //    (needs to be first because var_ptr is DUMMY)
      // -------------------------------------

      // Types: (FUNCTION)
      // Any variable that is in the HT will be differentiated accordingly. 0 otherwise
      case (Expression.CREF(), DifferentiationType.FUNCTION, SOME(diff_map)) algorithm
        strippedCref := ComponentRef.stripSubscriptsAll(exp.cref);
        // discrete variables (e.g. for-loop iterators with the name of a local) have no derivative
        if not Type.isDiscrete(Type.arrayElementType(exp.ty)) and UnorderedMap.contains(strippedCref, diff_map) then
          // get the derivative and reapply subscripts
          derCref := UnorderedMap.getOrFail(strippedCref, diff_map);
          derCref := ComponentRef.copySubscripts(exp.cref, derCref);
          res     := Expression.fromCref(derCref);
        elseif not Type.isDiscrete(Type.arrayElementType(exp.ty)) and isSome(derivativeOfPrefix(strippedCref, diff_map)) then
          // a field of a record input, e.g. s.T -> $Ds.T
          SOME(derCref) := derivativeOfPrefix(strippedCref, diff_map);
          derCref := ComponentRef.copySubscripts(exp.cref, derCref);
          res     := Expression.fromCref(derCref);
        elseif Type.isArray(exp.ty) and not Type.hasKnownSize(exp.ty) then
          // an input of unknown size, e.g. a[:], has the zero derivative fill(0, size(a, 1), ...)
          res     := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.FILL_FUNC,
            makeZero(Type.arrayElementType(exp.ty)) :: list(Expression.SIZE(exp, SOME(Expression.INTEGER(i))) for i in 1:Type.dimensionCount(exp.ty)),
            Variability.CONTINUOUS, NFPrefixes.Purity.PURE, exp.ty));
        else
          res     := makeZero(exp.ty);
        end if;
      then (res, diffArguments);

      // Types: (SIMPLE, TIME)
      // a record variable is differentiated fieldwise, D(r)/dr.x => R(1, 0, ...)
      case (Expression.CREF(), _, _)
        guard((diffArguments.diffType == DifferentiationType.SIMPLE or diffArguments.diffType == DifferentiationType.TIME)
          and Type.isRecord(exp.ty) and not ComponentRef.isEqual(exp.cref, diffArguments.diffCref)
          and BVariable.checkCref(exp.cref, BVariable.isRecord, sourceInfo()))
      then differentiateRecordCref(exp, diffArguments);

      // -------------------------------------
      //    Generic Rules
      // -------------------------------------

      // Types: (TIME)
      // differentiate time cref => 1
      case (Expression.CREF(), DifferentiationType.TIME, _)
        guard(ComponentRef.isTime(exp.cref))
      then (Expression.makeOne(exp.ty), diffArguments);

      // Types: not (TIME)
      // differentiate time cref => 0
      case (Expression.CREF(), _, _)
        guard(ComponentRef.isTime(exp.cref))
      then (makeZero(exp.ty), diffArguments);

      // Types: (ALL)
      // differentiate start cref => 0
      // start variables solved in an algebraic loop of the initial system are inner variables of its jacobian.
      case (Expression.CREF(), _, _)
        guard(BVariable.isStart(var_ptr) and not isJacobianUnknown(exp.cref, diffArguments))
      then (makeZero(exp.ty), diffArguments);

      // ToDo: Records, Arrays, WILD (?)

      // Types: (SIMPLE)
      //  D(x)/dx => 1
      case (Expression.CREF(), DifferentiationType.SIMPLE, _)
        guard(ComponentRef.isEqual(exp.cref, diffArguments.diffCref))
      then (makeOne(exp.ty), diffArguments);

      // Types: (SIMPLE)
      // D(y)/dx => 0
      case (Expression.CREF(), DifferentiationType.SIMPLE, _)
      then (makeZero(exp.ty), diffArguments);

      // Types: (ALL)
      // Known variables, except for top level inputs have a 0-derivative.
      // parameters solved in the initial system are seeds or inner variables of its jacobians.
      case (Expression.CREF(), _, _)
        guard(BVariable.isParamOrConst(var_ptr) and
              not (ComponentRef.isTopLevel(exp.cref) and BVariable.isInput(var_ptr))
              and not BVariable.isOptimizable(var_ptr) /* TODO? */
              and not isJacobianUnknown(exp.cref, diffArguments))
      then (makeZero(exp.ty), diffArguments);

      // -------------------------------------
      //    Special rules for Type: TIME
      // -------------------------------------

      // Types: (TIME)
      // D(discrete)/d(x) = 0
      case (Expression.CREF(), DifferentiationType.TIME, _)
        guard(BVariable.isDiscrete(var_ptr) or BVariable.isDiscreteState(var_ptr))
      then (makeZero(exp.ty), diffArguments);

      // Types: (TIME)
      // known derivatives by state order
      case (Expression.CREF(), DifferentiationType.TIME, _)
        guard(hasStateOrder(exp.cref, diffArguments.state_order, diffArguments.iterators)) algorithm
        SOME(state_order) := diffArguments.state_order;
        res := StateOrder.derivative(UnorderedMap.getOrFail(ComponentRef.stripSubscriptsAll(exp.cref), state_order), exp.cref);
      then (res, diffArguments);

      // Types: (TIME)
      // DUMMY_STATES => DUMMY_DER
      case (Expression.CREF(), DifferentiationType.TIME, _)
        guard(BVariable.isDummyState(var_ptr))
      then (Expression.fromCref(BVariable.getPartnerCref(exp.cref, BVariable.getVarDummyDer)), diffArguments);

      // Types: (TIME)
      // D(x)/dtime --> der(x) --> $DER.x
      // STATE => STATE_DER
      case (Expression.CREF(), DifferentiationType.TIME, _)
        guard(BVariable.isState(var_ptr))
      then (Expression.fromCref(BVariable.getPartnerCref(exp.cref, BVariable.getVarDer)), diffArguments);

      // Types: (TIME)
      // D(y)/dtime --> der(y) --> $DER.y
      // ALGEBRAIC => STATE_DER
      // make y a state and add new STATE_DER
      case (Expression.CREF(), DifferentiationType.TIME, _)
        guard(BVariable.isContinuous(var_ptr, false))
        algorithm
          // create derivative
          (derCref, der_ptr) := BVariable.makeDerVar(exp.cref);
          // add derivative to new_vars
          diffArguments.new_vars := der_ptr :: diffArguments.new_vars;
          // update algebraic variable to be a state
          BVariable.setStateDerivativeVar(var_ptr, der_ptr);
      then (Expression.fromCref(derCref), diffArguments);

      // -------------------------------------
      //    Special rules for Type: JACOBIAN
      // -------------------------------------

      // Types: (JACOBIAN)
      // DAE mode: der(x) is no unknown => $DAE_CJ * D(x), cj is given by the DAE solver
      case (Expression.CREF(), DifferentiationType.JACOBIAN, _)
        guard(BVariable.isStateDerivative(var_ptr) and not isJacobianUnknown(exp.cref, diffArguments))
      algorithm
        (res, diffArguments) := differentiateComponentRef(Expression.fromCref(
          BVariable.getPartnerCref(exp.cref, BVariable.getVarState, diffArguments.scalarized)), diffArguments);
        res := Expression.BINARY(Expression.fromCref(DAE_CJ),
          if Type.isArray(exp.ty) then Operator.makeScalarArray(exp.ty, NFOperator.Op.MUL, false) else Operator.makeMul(exp.ty), res);
      then (res, diffArguments);

      // Types: (JACOBIAN)
      // cref in diff_map => get $SEED or $pDER variable from hash table
      case (Expression.CREF(), DifferentiationType.JACOBIAN, SOME(diff_map))
        guard(diffArguments.scalarized)
      algorithm
        if Type.isRecord(exp.ty) and isMixedRecordDerivative(ComponentRef.stripSubscriptsAll(exp.cref), diff_map) then
          // a record with a seed of its own whose fields are not all seeds is differentiated fieldwise
          (res, diffArguments) := differentiateRecordCref(exp, diffArguments);
        elseif UnorderedMap.contains(exp.cref, diff_map) then
          res := Expression.fromCref(UnorderedMap.getOrFail(exp.cref, diff_map));

          // Accumulate adjoint contribution: append current_grad to list at key exp.cref.
          if diffArguments.collectAdjoints then
            UnorderedMap.tryAddUpdate(exp.cref, function updateAdjointList(current_grad = diffArguments.current_grad), Util.getOption(diffArguments.adjoint_map));
          end if;
        else
          // an array whose elements are in diff_map (e.g. a partially torn array) is differentiated
          // elementwise, everything else that is not in diff_map gets differentiated to zero
          hasSetSub := false;
          elem_crefs := {};
          if Type.isArray(exp.ty) and Type.hasKnownSize(exp.ty) and Type.sizeOf(exp.ty) <= Flags.getConfigInt(Flags.MAX_ARRAY_EXPANSION) then
            elem_crefs := listReverse(ComponentRef.scalarizeAll(exp.cref, false));
            for c in elem_crefs loop
              if UnorderedMap.contains(c, diff_map) then
                hasSetSub := true;
                break;
              end if;
            end for;
          end if;
          if hasSetSub then
            elem_exps := {};
            for c in elem_crefs loop
              (elem_res, diffArguments) := differentiateComponentRef(Expression.fromCref(c), diffArguments);
              elem_exps := elem_res :: elem_exps;
            end for;
            res := makeShapedArray(exp.ty, listReverse(elem_exps));
          elseif Type.isRecord(exp.ty) then
            (res, diffArguments) := differentiateRecordCref(exp, diffArguments);
          else
            res := differentiateIteratorElement(exp, diffArguments, diff_map);
          end if;
        end if;
      then (res, diffArguments);

      // Types: (JACOBIAN)
      // cref in diff_map => get $SEED or $pDER variable from hash table
      case (Expression.CREF(), DifferentiationType.JACOBIAN, SOME(diff_map))
        guard(not diffArguments.scalarized)
      algorithm
        strippedCref := ComponentRef.stripSubscriptsAll(exp.cref);
        expCrefSubscripts := ComponentRef.subscriptsAllFlat(exp.cref);
        if Flags.isSet(Flags.DEBUG_ADJOINT) then
          dbg("[dCREF:JAC] cref=" + ComponentRef.toString(exp.cref)
              + " | stripped=" + ComponentRef.toString(strippedCref)
              + " | subs=" + Subscript.toStringList(expCrefSubscripts));
        end if;
        if Type.isRecord(exp.ty) and isMixedRecordDerivative(strippedCref, diff_map) then
          (res, diffArguments) := differentiateRecordCref(exp, diffArguments);
        elseif UnorderedMap.contains(exp.cref, diff_map) then
          // exp.cref is itself one of this Jacobian's own registered unknowns:
          // use it directly rather than falling through to the base-cref template,
          // which may belong to an unrelated element sharing the same base cref.
          derCref := UnorderedMap.getOrFail(exp.cref, diff_map);
          if Flags.isSet(Flags.DEBUG_ADJOINT) then
            dbg("[dCREF:JAC] exact match -> " + ComponentRef.toString(derCref));
          end if;
          res := Expression.fromCref(derCref);
          if diffArguments.collectAdjoints then
            // Accumulate into the derivative (pDER/SEED) cref's own adjoint slot, not
            // the source variable's - matches the base-cref-fallback branch below, whose
            // adjointKey is likewise derived from derCref, never from exp.cref directly.
            if not UnorderedMap.contains(derCref, Util.getOption(diffArguments.adjoint_map)) then
              UnorderedMap.tryAdd(derCref, {}, Util.getOption(diffArguments.adjoint_map));
            end if;
            UnorderedMap.tryAddUpdate(derCref, function updateAdjointList(current_grad = diffArguments.current_grad), Util.getOption(diffArguments.adjoint_map));
          end if;
        elseif UnorderedMap.contains(strippedCref, diff_map) then
          // get the derivative and reapply subscripts
          derCref := UnorderedMap.getOrFail(strippedCref, diff_map);
          if Flags.isSet(Flags.DEBUG_ADJOINT) then
            dbg("[dCREF:JAC] mapped -> " + ComponentRef.toString(derCref));
          end if;
          // Strip subscripts from derCref before copying: diff_map[base] may store a
          // subscripted element seed (partial-slice NLS iter vars). Stripping ensures
          // exp.cref subscripts (including iterators) merge onto an unsubscripted template.
          res     := Expression.fromCref(ComponentRef.copySubscripts(exp.cref, ComponentRef.stripSubscriptsAll(derCref)));
          if Flags.isSet(Flags.DEBUG_ADJOINT) then
            dbg("[dCREF:JAC] get variable for derivative cref: " + NBVariable.pointerToString(NBVariable.getVarPointer(derCref, sourceInfo())));
          end if;
          if diffArguments.collectAdjoints then // if derCref is on the rhs then collect adjoint (collectAdjoints is false when differentiating lhs)
            adjointKey := ComponentRef.copySubscripts(exp.cref, ComponentRef.stripSubscriptsAll(derCref));
            if not UnorderedMap.contains(adjointKey, Util.getOption(diffArguments.adjoint_map)) then
              UnorderedMap.tryAdd(adjointKey, {}, Util.getOption(diffArguments.adjoint_map));
            end if;
            UnorderedMap.tryAddUpdate(adjointKey, function updateAdjointList(current_grad = diffArguments.current_grad), Util.getOption(diffArguments.adjoint_map));
          else
            if Flags.isSet(Flags.DEBUG_ADJOINT) then
              dbg("[dCREF:JAC] collectAdjoints=false, skip append");
            end if;
          end if;
        else
          // a cref with a set/array-valued subscript whose individual scalar elements
          // are each registered in diff_map (e.g. i_s[{1, 2}] when the Jacobian's seeds
          // are the individual i_s[1]/i_s[2], as produced for a torn slice's residual
          // equation -- see NBTearing.scalarSlices) has no single matching diff_map
          // entry of its own: neither the exact nor the whole-base-stripped lookup
          // above can find it, so without this the symbolic derivative fell through to
          // a hardcoded zero, silently producing a zero column in the analytical
          // Jacobian for those seeds. Differentiate it elementwise instead, matching how
          // dependency collection resolves the same shape of cref (see
          // NBAdjacency.collectDependenciesCref).
          hasSetSub := false;
          for s in ComponentRef.subscriptsAllFlat(exp.cref) loop
            // WHOLE (":") and SLICE (e.g. "1:3") are ordinary range subscripts, not
            // the literal/array-valued INDEX subscript case (e.g. "{1, 2}") this is
            // meant to catch -- see NBAdjacency.collectDependenciesCref.
            if not Subscript.isScalar(s) and not Subscript.isSliced(s) then
              hasSetSub := true;
            end if;
          end for;
          // a slice (e.g. i[1:2]) of variables whose elements are the seeds needs to be expanded as well
          if not hasSetSub and Type.isArray(exp.ty) and Type.hasKnownSize(exp.ty) and Type.sizeOf(exp.ty) <= Flags.getConfigInt(Flags.MAX_ARRAY_EXPANSION) then
            for c in listReverse(ComponentRef.scalarizeAll(exp.cref, false)) loop
              if UnorderedMap.contains(c, diff_map) then
                hasSetSub := true;
                break;
              end if;
            end for;
          end if;
          if not hasSetSub then
            // no set-valued subscript to expand (e.g. a fully bare/unsubscripted
            // matrix cref like Rot_dq): keep the original whole-type zero, since
            // building it element-by-element would flatten its shape and break
            // codegen for multi-dimensional types.
            if Type.isRecord(exp.ty) then
              (res, diffArguments) := differentiateRecordCref(exp, diffArguments);
            else
              res := differentiateIteratorElement(exp, diffArguments, diff_map);
            end if;
          else
            elem_crefs := listReverse(ComponentRef.scalarizeAll(exp.cref, false));
            elem_exps := {};
            for c in elem_crefs loop
              (elem_res, diffArguments) := differentiateComponentRef(Expression.fromCref(c), diffArguments);
              elem_exps := elem_res :: elem_exps;
            end for;
            res := makeShapedArray(exp.ty, listReverse(elem_exps));
          end if;
        end if;
      then (res, diffArguments);

      else algorithm
        // maybe add failtrace here and allow failing
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
      then fail();

    end match;
  end differentiateComponentRef;

  function hasStateOrder
    input ComponentRef cref;
    input Option<UnorderedMap<ComponentRef, StateOrder>> state_order;
    input list<NBEquation.Iterator> iters;
    output Boolean b;
  protected
    UnorderedMap<ComponentRef, StateOrder> map;
  algorithm
    b := match state_order
      case SOME(map) then match UnorderedMap.get(ComponentRef.stripSubscriptsAll(cref), map)
        local
          StateOrder order;
        case SOME(order) then StateOrder.covers(order, cref, iters);
        else false;
      end match;
      else false;
    end match;
  end hasStateOrder;

  function makeShapedArray
    "Builds an array expression of type ty from its scalar elements given in row-major
     order. A multi-dimensional type gets one nested array per leading dimension, e.g.
     Real[2, 1] with {a, b} becomes {{a}, {b}}, so that the shape matches the type. A flat
     array of scalars typed as a matrix breaks the code generation."
    input Type ty;
    input list<Expression> elems "row-major";
    output Expression res;
  protected
    list<Dimension> dims = Type.arrayDims(ty);
    Type row_ty;
    Integer row_size, n_rows;
    list<Expression> rows = {}, row, remaining = elems;
  algorithm
    if listLength(dims) < 2 then
      res := Expression.makeArray(ty, listArray(elems));
    else
      row_ty := Type.ARRAY(Type.arrayElementType(ty), listRest(dims));
      row_size := Type.sizeOf(row_ty);
      if row_size < 1 or listLength(elems) <> row_size * Dimension.size(listHead(dims)) then
        // sizes that do not add up, keep the previous (flat) result rather than guess
        res := Expression.makeArray(ty, listArray(elems));
      else
        n_rows := Dimension.size(listHead(dims));
        for i in 1:n_rows loop
          (row, remaining) := List.split(remaining, row_size);
          rows := makeShapedArray(row_ty, row) :: rows;
        end for;
        res := Expression.makeArray(ty, listArray(listReverse(rows)));
      end if;
    end if;
  end makeShapedArray;

  function derivativeOfPrefix
    "The derivative of a cref whose prefix has a derivative, e.g. s.T -> $Ds.T if s -> $Ds."
    input ComponentRef cref "without subscripts";
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    output Option<ComponentRef> derCref;
  algorithm
    derCref := match cref
      local
        ComponentRef rest, der_rest;
      case ComponentRef.CREF(restCref = rest as ComponentRef.CREF()) algorithm
        if UnorderedMap.contains(rest, diff_map) then
          derCref := SOME(ComponentRef.prepend(UnorderedMap.getOrFail(rest, diff_map), cref));
        else
          derCref := match derivativeOfPrefix(rest, diff_map)
            case SOME(der_rest) then SOME(ComponentRef.prepend(der_rest, cref));
            else NONE();
          end match;
        end if;
      then derCref;
      else NONE();
    end match;
  end derivativeOfPrefix;

  function isMixedRecordDerivative
    "true if the fields of a record do not all have derivatives of the same kind as the record itself,
    e.g. a torn record with seeds and inner variables. It has to be differentiated fieldwise then."
    input ComponentRef cref;
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    output Boolean b = false;
  protected
    Option<ComponentRef> der_opt = UnorderedMap.get(cref, diff_map);
    String root;
  algorithm
    if isSome(der_opt) and BVariable.checkCref(cref, BVariable.isRecord, sourceInfo()) then
      root := crefRoot(Util.getOption(der_opt));
      for child in BVariable.getRecordChildrenCref(cref) loop
        b := match UnorderedMap.get(ComponentRef.stripSubscriptsAll(child), diff_map)
          local
            ComponentRef child_der;
          case SOME(child_der) then crefRoot(child_der) <> root;
          else true;
        end match;
        if b then break; end if;
      end for;
    end if;
  end isMixedRecordDerivative;

  function crefRoot
    input ComponentRef cref;
    output String root = listHead(Util.stringSplitAtChar(ComponentRef.toString(cref), "."));
  end crefRoot;

  function makeZero
    "Expression.makeZero, but records without a '0' operator are zero field by field"
    input Type ty;
    output Expression zero;
  protected
    InstNode node;
    list<Expression> fields = {};
  algorithm
    zero := match ty
      case Type.COMPLEX() guard(Type.isRecord(ty) and not Class.hasOperator("'0'", InstNode.getClass(Type.complexNode(ty)))) algorithm
        node := Type.complexNode(ty);
        for comp in Class.getComponents(InstNode.getClass(node)) loop
          fields := makeZero(InstNode.getType(comp)) :: fields;
        end for;
      then Expression.makeRecord(InstNode.fullPath(node), ty, listReverse(fields));
      case Type.ARRAY() then Expression.fillType(ty, makeZero(Type.arrayElementType(ty)));
      case Type.TUPLE() then Expression.TUPLE(ty, list(makeZero(t) for t in ty.types));
      // strings and enumerations of a record have no derivative
      case Type.STRING() then Expression.STRING("");
      case Type.ENUMERATION() then Expression.makeEnumLiteral(ty, 1);
      else Expression.makeZero(ty);
    end match;
  end makeZero;

  function makeOne
    "Expression.makeOne, but records that are not operator records are one field by field"
    input Type ty;
    output Expression one;
  protected
    InstNode node;
    list<Expression> fields = {};
  algorithm
    one := match ty
      case Type.COMPLEX() guard(Type.isRecord(ty) and not Restriction.isOperatorRecord(Class.restriction(InstNode.getClass(Type.complexNode(ty))))) algorithm
        node := Type.complexNode(ty);
        for comp in Class.getComponents(InstNode.getClass(node)) loop
          fields := makeOne(InstNode.getType(comp)) :: fields;
        end for;
      then Expression.makeRecord(InstNode.fullPath(node), ty, listReverse(fields));
      case Type.ARRAY() then Expression.fillType(ty, makeOne(Type.arrayElementType(ty)));
      // strings and enumerations of a record have no derivative
      case Type.STRING() then Expression.STRING("");
      case Type.ENUMERATION() then Expression.makeEnumLiteral(ty, 1);
      else Expression.makeOne(ty);
    end match;
  end makeOne;

  function differentiateRecordCref
    "A record variable whose fields are differentiated on their own: Record(der(field1), ...)."
    input output Expression exp;
    input output DifferentiationArguments diffArguments;
  protected
    list<ComponentRef> children;
    list<Expression> elements = {};
    Expression elem;
    ComponentRef cref;
    Type ty;
  algorithm
    (cref, ty) := match exp
      case Expression.CREF() then (exp.cref, exp.ty);
      else (ComponentRef.EMPTY(), Type.UNKNOWN());
    end match;
    if Type.isRecord(ty) and BVariable.checkCref(cref, BVariable.isRecord, sourceInfo()) then
      children := BVariable.getRecordChildrenCref(cref);
      if List.compareLength(children, Type.recordFields(ty)) == 0 then
        for child in children loop
          // strings and enumerations have no derivative, keep them
          if Type.isString(ComponentRef.getSubscriptedType(child)) or Type.isEnumeration(ComponentRef.getSubscriptedType(child)) then
            elem := Expression.fromCref(child);
          else
            (elem, diffArguments) := differentiateComponentRef(Expression.fromCref(child), diffArguments);
          end if;
          elements := elem :: elements;
        end for;
      end if;
    end if;
    if listEmpty(elements) then
      exp := Expression.makeZero(Expression.typeOf(exp));
    else
      exp := Expression.makeRecord(InstNode.fullPath(Type.complexNode(ty)), ty, listReverse(elements));
    end if;
  end differentiateRecordCref;

  function differentiateIteratorElement
    "An element of an array with iterator subscripts (e.g. x[i] in a reduction) whose
    elements are seeds on their own: {der(x[1]), ..., der(x[n])}[i]. Zero otherwise."
    input Expression exp;
    input DifferentiationArguments diffArguments;
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    output Expression res;
  protected
    ComponentRef base;
    list<Subscript> subs;
    list<ComponentRef> elem_crefs;
    list<Expression> elem_exps = {};
    Expression elem_res;
    Type base_ty;
    DifferentiationArguments args = diffArguments;
    Boolean found;
  algorithm
    res := Expression.makeZero(Expression.typeOf(exp));
    // subscripts of all parts, e.g. module[i].x for a component array
    (base, subs) := match exp
      case Expression.CREF() then (ComponentRef.stripSubscriptsAll(exp.cref), ComponentRef.subscriptsAllFlat(exp.cref));
      else (ComponentRef.EMPTY(), {});
    end match;
    if listEmpty(subs) or List.all(subs, Subscript.isLiteral) then return; end if;
    base_ty := ComponentRef.getSubscriptedType(base, true);
    if not Type.isArray(base_ty) or Type.sizeOf(base_ty) > Flags.getConfigInt(Flags.MAX_ARRAY_EXPANSION) then return; end if;
    elem_crefs := listReverse(ComponentRef.scalarizeAll(base, false));
    found := false;
    for c in elem_crefs loop
      if UnorderedMap.contains(c, diff_map) then
        found := true;
        break;
      end if;
    end for;
    if not found then return; end if;
    for c in elem_crefs loop
      (elem_res, args) := differentiateComponentRef(Expression.fromCref(c), args);
      elem_exps := elem_res :: elem_exps;
    end for;
    res := Expression.applySubscripts(subs, makeShapedArray(base_ty, listReverse(elem_exps)));
  end differentiateIteratorElement;

  constant ComponentRef DAE_CJ = ComponentRef.CREF(NFInstNode.NodeHandle.VALUE(InstNode.NAME_NODE("$DAE_CJ")), {}, Type.REAL(), NFComponentRef.Origin.CREF, ComponentRef.EMPTY());

  function isJacobianUnknown
    "true if the cref has a seed or partial derivative variable in a jacobian"
    input ComponentRef cref;
    input DifferentiationArguments diffArguments;
    output Boolean b;
  algorithm
    b := match (diffArguments.diffType, diffArguments.diff_map)
      local
        UnorderedMap<ComponentRef, ComponentRef> diff_map;
      case (DifferentiationType.JACOBIAN, SOME(diff_map))
        then UnorderedMap.contains(cref, diff_map) or UnorderedMap.contains(ComponentRef.stripSubscriptsAll(cref), diff_map);
      else false;
    end match;
  end isJacobianUnknown;

  function differentiateComponentRefNoCollect
    input output Expression exp;
    input output DifferentiationArguments diffArguments;
  protected
    Boolean oldCollect;
  algorithm
    if isSome(diffArguments.adjoint_map) then
      oldCollect := diffArguments.collectAdjoints;
      diffArguments.collectAdjoints := false;
      (exp, diffArguments) := differentiateComponentRef(exp, diffArguments);
      diffArguments.collectAdjoints := oldCollect;
    else
      (exp, diffArguments) := differentiateComponentRef(exp, diffArguments);
    end if;
  end differentiateComponentRefNoCollect;

  function isRelatedCref
    "true if the expression is a cref of the same variable, one of its records or one of its fields"
    input Expression exp;
    input String name "of the cref without subscripts";
    output Boolean b;
  protected
    String other;
  algorithm
    b := match exp
      case Expression.CREF() algorithm
        other := ComponentRef.toString(ComponentRef.stripSubscriptsAll(exp.cref));
      then other == name or StringUtil.startsWith(name, other + ".") or StringUtil.startsWith(other, name + ".");
      else false;
    end match;
  end isRelatedCref;

  function differentiateVariablePointer
    input Pointer<Variable> var_ptr;
    input Pointer<DifferentiationArguments> diffArguments_ptr;
    output Pointer<Variable> diff_ptr;
  protected
    DifferentiationArguments diffArguments = Pointer.access(diffArguments_ptr);
    Variable var = Pointer.access(var_ptr);
    Expression crefExp;
  algorithm
    (crefExp, diffArguments) := differentiateComponentRefNoCollect(Expression.fromCref(var.name), diffArguments);
    diff_ptr := match crefExp
      case Expression.CREF(cref = ComponentRef.EMPTY()) then Pointer.create(NBVariable.DUMMY_VARIABLE);
      case Expression.CREF(cref = ComponentRef.WILD())  then Pointer.create(NBVariable.DUMMY_VARIABLE);
      case Expression.CREF() then BVariable.getVarPointer(crefExp.cref, sourceInfo());
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + Variable.toString(var)
          + " because the result is expected to be a variable but turned out to be " + Expression.toString(crefExp) + "."});
      then fail();
    end match;
    Pointer.update(diffArguments_ptr, diffArguments);
  end differentiateVariablePointer;

  function differentiateCall
  "Differentiate builtin function calls
  1. if the function is builtin -> use hardcoded logic
  2. if the function is not builtin -> check if there is a 'fitting' derivative defined.
    - 'fitting' means that all the zeroDerivative annotations have to hold
    2.1 fitting function found -> use it
    2.2 fitting function not found -> differentiate the body of the function
  ToDo: respect the 'order' of the derivative when differentiating!"
    input output Expression exp "Has to be Expression.CALL()";
    input output DifferentiationArguments diffArguments;
  protected
    constant Boolean debug = false;
  algorithm
    if debug then
      print("\nDifferentiate Exp-Call: "+ Expression.toString(exp) + "\n");
    end if;

    (exp, diffArguments) := match exp
      local
        Expression ret, arg;
        Call call;
        Option<Function> func_opt, der_func_opt;
        Function func, der_func, fit_func;
        Option<Expression> der_arg_opt;
        list<String> zero_inputs = {};
        list<Expression> arguments = {};
        list<tuple<Expression, InstNode>> arguments_inputs;
        InstNode inp;
        Boolean isCont, isReal, isFunc, isSkipped, skippedVarying = false;
        // interface map. If the map contains a variable it has a zero derivative
        // if the value is "true" it has to be stripped from the interface
        // (it is possible that a variable has a zero derivative, but still appears in the interface)
        UnorderedMap<String, Boolean> interface_map;

      // for array constructors only differentiate the argument
      case ret as Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR()) algorithm
        (arg, diffArguments) := differentiateExpression(call.exp, diffArguments);
        call.exp := arg;
        ret.call := call;
      then (ret, diffArguments);

      // handle reductions
      case Expression.CALL(call = call as Call.TYPED_REDUCTION()) algorithm
        (ret, diffArguments) := differentiateReduction(AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn)), exp, diffArguments);
      then (ret, diffArguments);

      // builtin functions
      case Expression.CALL(call = call as Call.TYPED_CALL()) guard(Function.isBuiltin(call.fn)) algorithm
        (ret, diffArguments) := differentiateBuiltinCall(AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn)), exp, diffArguments);
      then (ret, diffArguments);

      // a call that does not depend on the variable has a zero derivative,
      // its derivative function might not even be applicable (e.g. external object inputs)
      case Expression.CALL(call = call as Call.TYPED_CALL())
        guard(diffArguments.diffType == DifferentiationType.SIMPLE
          and not Expression.contains(exp, function isRelatedCref(name = ComponentRef.toString(ComponentRef.stripSubscriptsAll(diffArguments.diffCref)))))
      then (makeZero(Expression.typeOf(exp)), diffArguments);

      // user defined functions
      case Expression.CALL(call = call as Call.TYPED_CALL()) algorithm
        func_opt := UnorderedMap.get(call.fn.path, diffArguments.funcMap);
        if isSome(func_opt) then
          // The function is in the function tree
          SOME(func) := func_opt;
          interface_map := UnorderedMap.new<Boolean>(stringHashDjb2, stringEqual);

          // build interface map to check if a function fits
          // save all inputs that would end up in a zero derivative in a map
          arguments_inputs := List.zip(call.arguments, func.inputs);
          for tpl in arguments_inputs loop
            (arg, inp) := tpl;
            // check if it is (or contains) something continuous -- do not check for functions
            // (differentiating a function inside a function) since crefs are not lowered
            // there, assume continuous. Use an OR-fold (does this expression contain AT LEAST
            // ONE continuous variable), not isContinuous's ALL-fold (are ALL crefs in it
            // continuous): a mixed expression like a constant parameter times a genuinely
            // time-varying variable (e.g. "e * a", a unit-vector parameter times an
            // acceleration) genuinely needs differentiating -- isContinuous's ALL-fold wrongly
            // judged it "not continuous" purely because the parameter "e" is present, silently
            // dropping every argument built this way from the derivative computation entirely.
            isCont := ((diffArguments.diffType == DifferentiationType.FUNCTION) or BackendUtil.containsContinuousVar(arg));

            // input type has to be real value or a function pointer, skip if its in the interface diff info
            // records are differentiated fieldwise
            isReal    := isRealOrRecord(arg);
            isFunc    := InstNode.isFunction(inp);
            isSkipped := Util.applyOptionOrDefault(func.interfaceDiffInfo, function UnorderedSet.contains(key = inp), false);
            // an input that an earlier derivative differentiated has a derivative input.
            // That is its derivative if the call passes the derivative of arg to it, else it is zero.
            der_arg_opt := if isSkipped and isReal then derivativeInputArgument(inp, arguments_inputs, Util.getOption(func.interfaceDiffInfo)) else NONE();
            if isSome(der_arg_opt) then
              if isDerivativeOf(Util.getOption(der_arg_opt), arg, diffArguments) then
                isSkipped := false;
              else
                zero_inputs := InstNode.name(inp) :: zero_inputs;
              end if;
            end if;
            if isSkipped or not (isFunc or (isCont and isReal)) then
              // add to map; if it is not Real also already set to true (always removed from interface)
              UnorderedMap.add(InstNode.name(inp), not (isFunc or isReal), interface_map);
            end if;
          end for;

          // try to get a fitting function from derivatives -> if none is found, differentiate
          fit_func := func;
          // a derivative that uses $fDER_x as the derivative of x does not fit a zero derivative of x.
          // A generated one with more derivative inputs would evaluate terms that vanish, e.g. log(x) in x^a.
          fit_func.derivatives := list(fn_der for fn_der guard(
            hasZeroDerivatives(fn_der, if isGeneratedDerivative(fn_der) then UnorderedMap.keyList(interface_map) else zero_inputs)
            and (diffArguments.diffType == DifferentiationType.TIME or Function.isExternal(func) or isGeneratedDerivative(fn_der)
              or isHomogeneousDerivative(fn_der, func))) in func.derivatives);
          der_func_opt := Function.getDerivative(fit_func, interface_map);
          if isSome(der_func_opt) then
            SOME(der_func) := der_func_opt;
            der_func := addDiffInfo(func, der_func, interface_map, diffArguments);
          elseif List.any(func.inputs, InstNode.isFunction) then
            // the body calls the function input, which has no derivative (e.g. solveOneNonlinearEquation)
            fail();
          elseif Function.isExternal(func) then
            // external functions without a derivative annotation have no body to differentiate
            fail();
          else
            (der_func, diffArguments) := differentiateFunction(func, interface_map, diffArguments);
          end if;

          for tpl in listReverse(arguments_inputs) loop
            (arg, inp) := tpl;
            isSkipped := Util.applyOptionOrDefault(func.interfaceDiffInfo, function UnorderedSet.contains(key = inp), false);
            // only keep the arguments which are not in the map or have value false
            if not (isSkipped or UnorderedMap.getOrDefault(InstNode.name(inp), interface_map, false)) then
              arguments := arg :: arguments;
            elseif (isSkipped or isRealOrRecord(arg)) and diffArguments.diffType <> DifferentiationType.FUNCTION and BackendUtil.containsContinuousVar(arg) then
              // inputs of a derivative function are not differentiated again, and noDerivative
              // excludes an input, but the derivative still depends on them
              skippedVarying := true;
            end if;
          end for;

          // differentiate type arguments and append to original ones
          (arguments, diffArguments) := List.mapFold(arguments, differentiateExpression, diffArguments);
          if diffArguments.diffType <> DifferentiationType.FUNCTION and not skippedVarying and List.all(arguments, isZeroDerivative)
             and not Type.isTuple(Expression.typeOf(exp))
             and (not Type.isArray(Expression.typeOf(exp)) or Type.hasKnownSize(Expression.typeOf(exp))) then
            // no argument depends on the differentiation variable (keeps the arguments out of the derivative)
            ret := makeZero(Expression.typeOf(exp));
          else
            arguments := listAppend(call.arguments, arguments);
            ret := Expression.CALL(Call.makeTypedCall(der_func, arguments, call.var, call.purity));
          end if;
        else
          // The function is not in the function tree and not builtin -> error
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName()
            + " failed because the function is not a builtin function and could not be found in the function tree: "
            + Expression.toString(exp)});
          fail();
        end if;
      then (ret, diffArguments);

      // If the call was not typed correctly by the frontend
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
      then fail();
    end match;

    if debug then
      print("Differentiate-ExpCall-result: " + Expression.toString(exp) + "\n");
    end if;
  end differentiateCall;

  function differentiateReduction
    "This function differentiates reduction expressions with respect to a given variable.
    Also creates and multiplies inner derivatives."
    input String name;
    input output Expression exp;
    input output DifferentiationArguments diffArguments;
  algorithm
    exp := match exp
      local
        Call call;
        Expression arg;

      case Expression.CALL(call = call as Call.TYPED_REDUCTION()) guard(name == "sum") algorithm
        (arg, diffArguments) := differentiateExpression(call.exp, diffArguments);
        call.exp := arg;
        exp.call := call;
      then exp;

      // ToDo: product, min, max

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of non-call expression: " + Expression.toString(exp)});
      then fail();
    end match;
  end differentiateReduction;

  function differentiateBuiltinCall
    "This function differentiates built-in call expressions with respect to a given variable.
    Also creates and multiplies inner derivatives."
    input String name;
    input output Expression exp;
    input output DifferentiationArguments diffArguments;
  protected
    // these need to be adapted to size and type of exp
    Operator.SizeClassification sizeClass = NFOperator.SizeClassification.SCALAR;
    Operator addOp = Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), Type.REAL());
    Operator mulOp = Operator.fromClassification((NFOperator.MathClassification.MULTIPLICATION, sizeClass), Type.REAL());
  algorithm
    // math functions that trigger events have the index of their event values as last argument
    exp := stripMathEventIndex(name, exp);
    exp := match exp
      local
        Integer i;
        Expression ret, ret1, ret2, arg1, arg2, arg3, diffArg1, diffArg2, diffArg3, current_grad = diffArguments.current_grad, cond1, cond2, cond, zero1, zero2, grad_x, grad_y, old_grad;
        list<Expression> rest, diffRest;
        Type ty;
        DifferentiationType diffType;
        Integer rY, rX;
        Boolean isReverse = isSome(diffArguments.adjoint_map);

        Type elTy;
        // sumG = G + Gᵀ
        Operator addM, subM;
        Expression sumG, triuG;

        // diagG = G .* I(n), I(n) from diagonal(ones(n))
        Integer nExp;
        Expression eyeNN;
        Operator mulEW;
        Expression diagG;

      // d/dz delay(x, delta) = (dt/dz - d delta/dz) * delay(der(x), delta)
      case Expression.CALL() guard(name == "delay")
      algorithm
        (arg1, arg2, arg3) := match Call.arguments(exp.call)
          case {arg1, arg2, arg3} then (arg1, arg2, arg3);
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        // if z = t then dt/dz = 1 else dt/dz = 0
        ret1 := Expression.REAL(if diffArguments.diffType == DifferentiationType.TIME then 1.0 else 0.0);
        // d delta/dz
        (ret2, diffArguments) := differentiateExpression(arg2, diffArguments);
        // dt/dz - d delta/dz
        ret2 := SimplifyExp.simplifyDump(Expression.MULTARY({ret1}, {ret2}, addOp), true, getInstanceName());
        if Expression.isZero(ret2) then
          ret := Expression.makeZero(Expression.typeOf(arg1));
        else
          diffType := diffArguments.diffType;
          diffArguments.diffType := DifferentiationType.TIME;
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
          diffArguments.diffType := diffType;
          exp.call := Call.setArguments(exp.call, {ret1, arg2, arg3});
          ret := Expression.MULTARY({ret2, exp}, {}, mulOp);
        end if;
      then ret;

      // SMOOTH
      case Expression.CALL() guard(name == "smooth")
      algorithm
        ret := match Call.arguments(exp.call)
          case {arg1 as Expression.INTEGER(i), arg2} guard(i > 0) algorithm
            (ret2, diffArguments) := differentiateExpression(arg2, diffArguments);
            exp.call := Call.setArguments(exp.call, {Expression.INTEGER(i-1), ret2});
          then exp;
          case {arg1 as Expression.INTEGER(i), arg2} algorithm
            (ret2, diffArguments) := differentiateExpression(arg2, diffArguments);
            exp := Expression.CALL(Call.makeTypedCall(
              fn          = NFBuiltinFuncs.NO_EVENT,
              args        = {ret2},
              variability = Expression.variability(ret2),
              purity      = NFPrefixes.Purity.PURE
            ));
          then exp;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
      then ret;

      case Expression.CALL() guard(name == "sum")
      algorithm
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        if isReverse then
          current_grad := diffArguments.current_grad;
          // sum is linear: propagate the scalar upstream adjoint to the array elements
          // by differentiating the argument with the upstream gradient already set.
          diffArguments.current_grad := current_grad;

          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);

          // restore upstream
          diffArguments.current_grad := current_grad;
        else
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
        end if;

        exp.call := Call.setArguments(exp.call, {ret1});
      then exp;

      // symmetric(A):
      // Forward: symmetric(dA/dz)
      // Reverse: grad_A = triu(G + Gᵀ) - diag(G)
      case Expression.CALL() guard(name == "symmetric")
      algorithm
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;

        if isReverse then
          current_grad := diffArguments.current_grad;

          // upstream gradient type (matrix)
          ty := Expression.typeOf(current_grad);
          // element type
          elTy := if Type.isArray(ty) then Type.arrayElementType(ty) else ty;
          // matrix dimension (assume square)
          nExp := Dimension.size(listHead(Type.arrayDims(Expression.typeOf(arg1))));

          // element-wise add / mul operators with full matrix type (not element type)
          addM := Operator.fromClassification(
            (NFOperator.MathClassification.ADDITION, NFOperator.SizeClassification.ELEMENT_WISE),
            ty);
          subM := Operator.fromClassification(
            (NFOperator.MathClassification.SUBTRACTION, NFOperator.SizeClassification.ELEMENT_WISE),
            ty);
          mulEW := Operator.fromClassification(
            (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.ELEMENT_WISE),
            ty);

          // sumG = G + Gᵀ   (binary)
          sumG := Expression.BINARY(
            current_grad,
            addM,
            typeTransposeCall(current_grad));

          // triu(sumG) = sumG .* triu(ones(n,n))  (binary)
          triuG := Expression.BINARY(
            sumG,
            mulEW,
            Expression.makeTriuMask(nExp, elTy));

          // I(n)
          eyeNN := Expression.makeIdentityMatrix(nExp, elTy);

          // diagG = G .* I  (binary)
          diagG := Expression.BINARY(
            current_grad,
            mulEW,
            eyeNN);

          // triu(G + Gᵀ) - diag(G)  (binary)
          diffArguments.current_grad := Expression.BINARY(
            triuG,
            subM,
            diagG);
        end if;

        // Forward: symmetric(dA/dz)
        (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);

        if isReverse then
          // restore upstream
          diffArguments.current_grad := current_grad;
        end if;
        exp.call := Call.setArguments(exp.call, {ret1});
      then exp;

      // diagonal(v):
      // Forward: diagonal(dv/dz)
      // Reverse: grad_v = diag(G)  (extract diagonal of upstream matrix)
      case Expression.CALL() guard(name == "diagonal")
      algorithm
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;

        if isReverse then
          current_grad := diffArguments.current_grad;
          // number of elements in v and in diagonal of G
          nExp := Dimension.size(listHead(Type.arrayDims(Expression.typeOf(arg1))));
          // Literal: [ G[1,1], G[2,2], ..., G[n,n] ]
          diffArguments.current_grad := extractDiagonalVector(current_grad, nExp, Expression.typeOf(arg1));
        end if;

        // Forward: diagonal(dv/dz)
        (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);

        if isReverse then
          // Restore upstream and return updated call
          diffArguments.current_grad := current_grad;
        end if;
        exp.call := Call.setArguments(exp.call, {ret1});
      then exp;

      // matrix(A)
      // Forward: matrix(dA/dz)
      // Reverse: let rX = ndims(A), G the upstream matrix:
      //   - if rX < 2: dropLastDimIndex1(G) (2-rX times)
      //   - if rX = 2: G
      //   - if rX > 2: promote(G, rX)
      case Expression.CALL() guard(name == "matrix")
      algorithm
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;

        if isReverse then
          current_grad := diffArguments.current_grad;
          // Rank of input A
          ty := Expression.typeOf(arg1);
          rX := if Type.isArray(ty) then Type.dimensionCount(ty) else 0;

          // Map upstream gradient back to A's shape
          grad_x := current_grad;

          // If A has rank < 2, drop trailing dims by indexing with 1
          if rX < 2 then
            for i in 1:(2 - rX) loop
              grad_x := dropLastDimIndex1(grad_x);
            end for;
          elseif rX > 2 then
            // If A has rank > 2 (with trailing singleton dims), promote G to rank rX
            grad_x := typePromoteCall(grad_x, rX);
          end if;

          // Recurse into A with mapped upstream gradient
          diffArguments.current_grad := grad_x;

          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);

          // restore upstream
          diffArguments.current_grad := current_grad;
        else
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
        end if;
        // Forward: matrix(dA/dz)
        exp.call := Call.setArguments(exp.call, {ret1});
      then exp;

      // Functions with one argument that differentiate "through"
      // through means that the derivative of the function wrt. its input is equal to the function of derivative of input
      // d/dz f(x) -> f(dx/dz)
      case Expression.CALL() guard(List.contains({"pre", "noEvent", "scalar", "vector", "transpose", "skew"}, name, stringEqual))
      algorithm
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
        exp.call := Call.setArguments(exp.call, {ret1});
      then exp;

      // Functions with two arguments that differentiate "through"
      // df(x,y)/dz = f(dx/dz, dy/dz)
      case Expression.CALL() guard(List.contains({"homotopy", "$OMC$inStreamDiv"}, name, stringEqual))
      algorithm
        (arg1, arg2) := match Call.arguments(exp.call)
          case {arg1, arg2} then (arg1, arg2);
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
        (ret2, diffArguments) := differentiateExpression(arg2, diffArguments);
        exp.call := Call.setArguments(exp.call, {ret1, ret2});
      then exp;

      // d/dz cat(k, A, B, C, ...) = cat(k, dA/dz, dB/dz, dC/dz, ...)
      case Expression.CALL() guard name == "cat"
      algorithm
        if isReverse then
          Error.addInternalError(getInstanceName() + " failed for: " + Expression.toString(exp) + "\nReverse Mode not implemented for `cat()`.", sourceInfo());
          fail();
        end if;

        arg1 :: rest := Call.arguments(exp.call);
        diffRest := {};
        for arg in listReverse(rest) loop
          (ret, diffArguments) := differentiateExpression(arg, diffArguments);
          diffRest := ret :: diffRest;
        end for;
        exp.call := Call.setArguments(exp.call, arg1 :: diffRest);
      then exp;

      // d/dz promote(A, n) = promote(dA/dz, n)
      case Expression.CALL() guard(name == "promote")
      algorithm
        (arg1, arg2) := match Call.arguments(exp.call)
          case {arg1, arg2} then (arg1, arg2);
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        if isReverse then
          rY := if Type.isArray(Expression.typeOf(exp)) then Type.dimensionCount(Expression.typeOf(exp)) else 0;
          rX := if Type.isArray(Expression.typeOf(arg1)) then Type.dimensionCount(Expression.typeOf(arg1)) else 0;
          current_grad := diffArguments.current_grad;
          old_grad := current_grad;
          for i in 1:max(0, rY - rX) loop
            current_grad := dropLastDimIndex1(current_grad);
          end for;
          diffArguments.current_grad := current_grad;
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
          diffArguments.current_grad := old_grad;
        else
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
        end if;
        exp.call := Call.setArguments(exp.call, {ret1, arg2});
      then exp;

      // d/dz identity(n) = zeros(n, n)
      case Expression.CALL() guard(name == "identity")
      algorithm
        // diffArguments.current_grad := Expression.makeZero(Expression.typeOf(exp));?
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
      then Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.FILL_FUNC,
          args        = {makeZero(Type.arrayElementType(Expression.typeOf(exp))), arg1, arg1},
          variability = Variability.CONSTANT,
          purity      = NFPrefixes.Purity.PURE,
          returnType  = Expression.typeOf(exp)
        ));

      // d/dz fill(x, n1, n2, ...) = fill(dx/dz, n1, n2, ...)
      case Expression.CALL() guard(name == "fill")
      algorithm
        // only differentiate 1st input
        arg1 :: rest := Call.arguments(exp.call);
        if isReverse then
          rY := if Type.isArray(Expression.typeOf(exp)) then Type.dimensionCount(Expression.typeOf(exp)) else 0;
          rX := if Type.isArray(Expression.typeOf(arg1)) then Type.dimensionCount(Expression.typeOf(arg1)) else 0;
          current_grad := diffArguments.current_grad;
          old_grad := current_grad;
          for i in 1:max(0, rY - rX) loop // reduce over all added dimensions with sum (TODO: change to only sum over added dimensions)
            current_grad := typeSumCall(current_grad); // sum over first (or last?) dimension
          end for;
          diffArguments.current_grad := current_grad;
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
          diffArguments.current_grad := old_grad;
        else
          (ret1, diffArguments) := differentiateExpression(arg1, diffArguments);
        end if;
        exp.call := Call.setArguments(exp.call, ret1 :: rest);
      then exp;

      // SEMI LINEAR
      // d sL(x, m1, m2)/dz = sL(x, dm1/dz, dm2/dz) + dx/dz * (if x >= 0 then m1 else m2)
      case Expression.CALL() guard(name == "semiLinear")
      algorithm
        (arg1, arg2, arg3) := match Call.arguments(exp.call)
          case {arg1, arg2, arg3} then (arg1, arg2, arg3);
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        current_grad := diffArguments.current_grad;

        if isReverse then
          cond := Expression.RELATION(
            arg1, // x
            Operator.makeGreaterEq(Expression.typeOf(arg1)),
            Expression.makeZero(Expression.typeOf(arg1)),
            -1);

          grad_x := Expression.IF(
            Expression.typeOf(arg1),
            cond,
            Expression.MULTARY({arg2, current_grad}, {}, mulOp), // d(positive_slope * x)/dx = positive_slope * current_grad
            Expression.MULTARY({arg3, current_grad}, {}, mulOp)  // d(negative_slope * x)/dx = negative_slope * current_grad
          );
          diffArguments.current_grad := grad_x;
        end if;

        // dx/dz, dm1/dz, dm2/dz
        (diffArg1, diffArguments) := differentiateExpression(arg1, diffArguments);
        diffArguments.current_grad := current_grad; // restore upstream
        (diffArg2, diffArguments) := differentiateExpression(arg2, diffArguments);
        (diffArg3, diffArguments) := differentiateExpression(arg3, diffArguments);

        // sL(x, dm1/dz, dm2/dz)
        exp.call := Call.setArguments(exp.call, {arg1, diffArg2, diffArg3});
        ret := exp;

        // only add second part if dx/dz is nonzero
        if not Expression.isZero(diffArg1) then
          ty    := Expression.typeOf(diffArg1);
          // x >= 0
          ret1  := Expression.RELATION(arg1, Operator.makeGreaterEq(ty), Expression.makeZero(ty), -1);
          // if x >= 0 then m1 else m2
          ret1  := Expression.IF(ty, ret1, arg2, arg3);
          // dx/dz * (if x >= 0 then m1 else m2)
          ret2  := Expression.MULTARY({diffArg1, ret1}, {}, mulOp);
          // sL(x, dm1/dz, dm2/dz) + dx/dz * (if x >= 0 then m1 else m2)
          ret   := Expression.MULTARY({ret, ret2}, {}, addOp);
        end if;
      then ret;

      // d/dz min(X) = (dX/dz)[argmin(X)]
      // d/dz max(X) = (dX/dz)[argmax(X)]
      // d/dz min(x,y) = if x < y then dx/dz else dy/dz
      // d/dz max(x,y) = if x > y then dx/dz else dy/dz
      case Expression.CALL() guard(name == "min" or name == "max")
      algorithm
        ret := match Call.arguments(exp.call)
          case {arg1} algorithm
            // dX/dz
            (diffArg1, diffArguments) := differentiateExpression(arg1, diffArguments);
            ty := Expression.typeOf(diffArg1);
            if Expression.isZero(diffArg1) then
              // make 0 of reduced type
              ret := Expression.makeZero(Type.arrayElementType(ty));
            else
              ret1 := Expression.CALL(Call.makeTypedCall(
                fn          = if name == "min" then NFBuiltinFuncs.ARG_MIN_ARR_REAL else NFBuiltinFuncs.ARG_MAX_ARR_REAL,
                args        = {arg1},
                variability = Expression.variability(arg1),
                purity      = NFPrefixes.Purity.PURE));
              ret := Expression.applySubscripts({Subscript.INDEX(ret1)}, diffArg1, true);
            end if;
          then ret;

          case {arg1, arg2} algorithm
            if isReverse then
              current_grad := diffArguments.current_grad;
              // Relation: for min use x<y; for max use x>y
              cond1 := Expression.RELATION(
                arg1,
                if name == "min" then Operator.makeLess(Expression.typeOf(arg1))
                                else Operator.makeGreater(Expression.typeOf(arg1)),
                arg2,
                -1);
              cond2 := Expression.RELATION(
                arg2,
                if name == "min" then Operator.makeLess(Expression.typeOf(arg2))
                                else Operator.makeGreater(Expression.typeOf(arg2)),
                arg1,
                -1);

              // Reverse local masks:
              // For min: grad_x = upstream if x<y else 0; grad_y = upstream if x>=y else 0
              // For max: grad_x = upstream if x>y else 0; grad_y = upstream if x<=y else 0
              zero1 := Expression.makeZero(Expression.typeOf(arg1));
              zero2 := Expression.makeZero(Expression.typeOf(arg2));

              grad_x := Expression.IF(
                Expression.typeOf(arg1),
                cond1,
                current_grad,
                zero1);

              grad_y := Expression.IF(
                Expression.typeOf(arg2),
                cond2,
                current_grad,
                zero2);

              // Reverse recurse arg1 with grad_x
              old_grad := diffArguments.current_grad;
              diffArguments.current_grad := grad_x;
              // dx/dz
              (diffArg1, diffArguments) := differentiateExpression(arg1, diffArguments);

              // Reverse recurse arg2 with grad_y
              diffArguments.current_grad := grad_y;
              // dy/dz
              (diffArg2, diffArguments) := differentiateExpression(arg2, diffArguments);

              // Restore upstream
              diffArguments.current_grad := old_grad;
            else
              // Forward: dx/dz and dy/dz
              (diffArg1, diffArguments) := differentiateExpression(arg1, diffArguments);
              (diffArg2, diffArguments) := differentiateExpression(arg2, diffArguments);
            end if;

            ty := Expression.typeOf(diffArg1);
            if Expression.isZero(diffArg1) and Expression.isZero(diffArg2) then
              ret := Expression.makeZero(ty);
            else
              // condition x < y or x > y
              ret1 := Expression.RELATION(arg1, if name == "min" then Operator.makeLess(ty) else Operator.makeGreater(ty), arg2, -1);
              // if condition then dx/dz else dy/dz
              ret := Expression.IF(ty, ret1, diffArg1, diffArg2);
            end if;
          then ret;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
      then ret;

      // only depends on the clock
      case Expression.CALL() guard(name == "interval")
      then Expression.makeZero(Expression.typeOf(exp));

      // Builtin function call with one argument
      // df(x)/dz = df/dx * dx/dz
      case Expression.CALL() guard List.hasOneElement(Call.arguments(exp.call))
      algorithm
        arg1 := match Call.arguments(exp.call)
          case {arg1} then arg1;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        // differentiate the call df/dx
        ret := differentiateBuiltinCall1Arg(name, arg1);
        if not Expression.isZero(ret) then
          current_grad := diffArguments.current_grad;

          diffArguments.current_grad := Expression.MULTARY({current_grad, ret}, {}, mulOp);
          // differentiate the argument (inner derivative) dx/dz
          (diffArg1, diffArguments) := differentiateExpression(arg1, diffArguments);

          diffArguments.current_grad := current_grad;
          ret := Expression.MULTARY({ret, diffArg1}, {}, mulOp);
        end if;
      then ret;

      // Builtin function call with two arguments
      // df(x,y)/dz = df/dx * dx/dz + df/dy * dy/dz
      case Expression.CALL() guard(listLength(Call.arguments(exp.call)) == 2)
      algorithm
        (arg1, arg2) := match Call.arguments(exp.call)
          case {arg1, arg2} then (arg1, arg2);
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp) + "."});
          then fail();
        end match;
        // differentiate the call
        (ret1, ret2) := differentiateBuiltinCall2Arg(name, arg1, arg2);             // df/dx and df/dy
        current_grad := diffArguments.current_grad;

        diffArguments.current_grad := Expression.MULTARY({current_grad, ret1}, {}, mulOp);
        (diffArg1, diffArguments) := differentiateExpression(arg1, diffArguments);  // dx/dz

        diffArguments.current_grad := Expression.MULTARY({current_grad, ret2}, {}, mulOp);
        (diffArg2, diffArguments) := differentiateExpression(arg2, diffArguments);  // dy/dz

        diffArguments.current_grad := current_grad;
        ret1 := Expression.MULTARY({ret1, diffArg1}, {}, mulOp);                    // df/dx * dx/dz
        ret2 := Expression.MULTARY({ret2, diffArg2}, {}, mulOp);                    // df/dy * dy/dz
        ret := Expression.MULTARY({ret1,ret2}, {}, addOp);                          // df/dx * dx/dz + df/dy * dy/dz
      then ret;

      // try some simple known cases
      case Expression.CALL() algorithm
        ret := match Call.functionNameLast(exp.call)
          case "sample" then Expression.BOOLEAN(false);
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
          then fail();
        end match;
      then ret;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of non-call expression: " + Expression.toString(exp)});
        then fail();
    end match;
  end differentiateBuiltinCall;

  function stripMathEventIndex
    "integer(x, index), floor(x, index), ceil(x, index), div(x, y, index) and mod(x, y, index)
    are differentiated like the functions without the index"
    input String name;
    input output Expression exp;
  protected
    list<Expression> args;
    Integer n;
  algorithm
    exp := match exp
      case Expression.CALL() algorithm
        args := Call.arguments(exp.call);
        n := listLength(args);
        if ((name == "integer" or name == "floor" or name == "ceil") and n == 2) or ((name == "div" or name == "mod") and n == 3) then
          exp.call := Call.setArguments(exp.call, List.firstN(args, n - 1));
        end if;
      then exp;
      else exp;
    end match;
  end stripMathEventIndex;

  function differentiateBuiltinCall1Arg
    "differentiate a builtin call with one argument."
    input String name;
    input Expression arg;
    output Expression derFuncCall;
  protected
    // these probably need to be adapted to the size and type of arg
    Operator.SizeClassification sizeClass = NFOperator.SizeClassification.SCALAR;
    Operator powOp = Operator.fromClassification((NFOperator.MathClassification.POWER, sizeClass), Type.REAL());
    Operator addOp = Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), Type.REAL());
    Operator mulOp = Operator.fromClassification((NFOperator.MathClassification.MULTIPLICATION, sizeClass), Type.REAL());
  algorithm
    derFuncCall := match name
      local
        Expression ret;

      // all these have integer values and therefore zero derivative
      case "sign"     then Expression.INTEGER(0);
      case "ceil"     then Expression.REAL(0.0);
      case "floor"    then Expression.REAL(0.0);
      case "integer"  then Expression.INTEGER(0);
      case "Integer"  then Expression.INTEGER(0);

      // abs(arg) -> sign(arg)
      case "abs" then Expression.CAST(
        Expression.typeOf(arg),
        Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.SIGN,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        )));

      // sqrt(arg) -> 0.5/arg^(0.5)
      case "sqrt" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(0.5));       // arg^0.5
        ret := Expression.MULTARY({Expression.REAL(0.5)}, {ret}, mulOp);  // 1/(2*arg^0.5)
      then ret;

      // sin(arg) -> cos(arg)
      case "sin" then Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.COS_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        ));

      // cos(arg) -> -sin(arg)
      case "cos" then Expression.negate(Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.SIN_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        )));

      // tan(arg) -> 1/cos(arg)^2
      // kabdelhak: ToDo - investigate numerical properties: 1+tan(arg)^2 maybe better?
      case "tan" algorithm
        ret := Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.COS_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE));                         // cos(arg)
        ret := Expression.BINARY(ret, powOp, Expression.REAL(2.0));       // cos(arg)^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, mulOp);  // 1/cos(arg)^2
      then ret;

      // asin(arg) -> 1/sqrt(1-arg^2)
      case "asin" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(2.0));       // arg^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, addOp);  // 1-arg^2
        ret := Expression.BINARY(ret, powOp, Expression.REAL(0.5));       // sqrt(1-arg^2)
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, mulOp);  // 1/sqrt(1-arg^2)
      then ret;

      // acos(arg) -> -1/sqrt(1-arg^2)
      case "acos" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(2.0));       // arg^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, addOp);  // 1-arg^2
        ret := Expression.BINARY(ret, powOp, Expression.REAL(0.5));       // sqrt(1-arg^2)
        ret := Expression.MULTARY({Expression.REAL(-1.0)}, {ret}, mulOp); // -1/sqrt(1-arg^2)
      then ret;

      // atan(arg) -> 1/(1+arg^2)
      case "atan" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(2.0));       // arg^2
        ret := Expression.MULTARY({Expression.REAL(1.0), ret}, {}, addOp);// 1+arg^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, mulOp);  // 1/(1+arg^2)
      then ret;

      // sinh(arg) -> cosh(arg)
      case "sinh" then Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.COSH_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        ));

      // cosh(arg) -> sinh(arg)
      case "cosh" then Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.SINH_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        ));

      // tanh(arg) -> 1-tanh(arg)^2
      case "tanh" algorithm
        ret := Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.TANH_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE));                         // tanh(arg)
        ret := Expression.BINARY(ret, powOp, Expression.REAL(2.0));       // tanh(arg)^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, addOp);  // 1-tanh(arg)^2
      then ret;

      // acosh(arg) -> 1/sqrt(arg^2-1)
      case "acosh" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(2.0));       // arg^2
        ret := Expression.MULTARY({ret}, {Expression.REAL(1.0)}, addOp);  // arg^2-1
        ret := Expression.BINARY(ret, powOp, Expression.REAL(0.5));       // sqrt(arg^2-1)
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, mulOp);  // 1/sqrt(arg^2-1)
      then ret;

      // asinh(arg) -> 1/sqrt(arg^2+1)
      case "asinh" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(2.0));         // arg^2
        ret := Expression.MULTARY({ret, Expression.REAL(1.0)}, {}, addOp);  // arg^2+1
        ret := Expression.BINARY(ret, powOp, Expression.REAL(0.5));         // sqrt(arg^2+1)
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, mulOp);    // 1/sqrt(arg^2+1)
      then ret;

      // atanh(arg) -> 1/(1-arg^2)
      case "atanh" algorithm
        ret := Expression.BINARY(arg, powOp, Expression.REAL(2.0));       // arg^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, addOp);  // 1-arg^2
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {ret}, mulOp);  // 1/(1-arg^2)
      then ret;

      // exp(arg) -> exp(arg)
      case "exp" then Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.EXP_REAL,
          args        = {arg},
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        ));

      // log(arg) -> 1/arg
      case "log" then Expression.MULTARY({Expression.REAL(1.0)}, {arg}, mulOp);

      // log10(arg) -> 1/(arg*log(10))
      case "log10" algorithm
        ret := Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.LOG_REAL,
          args        = {Expression.REAL(10.0)},
          variability = Variability.CONSTANT,
          purity      = NFPrefixes.Purity.PURE));                             // log(10)
        ret := Expression.MULTARY({Expression.REAL(1.0)}, {arg, ret}, mulOp); // 1/(arg*log(10))
      then ret;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + name});
      then fail();
    end match;
  end differentiateBuiltinCall1Arg;

  function differentiateBuiltinCall2Arg
    "differentiate a builtin call with two arguments."
    input String name;
    input Expression arg1;
    input Expression arg2;
    output Expression derFuncCall1;
    output Expression derFuncCall2;
  protected
    // these probably need to be adapted to the size and type of arg
    Operator.SizeClassification sizeClass = NFOperator.SizeClassification.SCALAR;
    Operator powOp = Operator.fromClassification((NFOperator.MathClassification.POWER, sizeClass), Type.REAL());
    Operator addOp = Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), Type.REAL());
    Operator mulOp = Operator.fromClassification((NFOperator.MathClassification.MULTIPLICATION, sizeClass), Type.REAL());
  algorithm
    (derFuncCall1, derFuncCall2) := match name
      local
        Expression exp1, exp2, ret1, ret2;

      // div(arg1, arg2) truncates the fractional part of arg1/arg2 so it has discrete values
      // therefore it has zero derivative where it's defined
      case "div" then (Expression.INTEGER(0), Expression.INTEGER(0));

      // d/darg1 mod(arg1, arg2) -> 1
      // d/darg2 mod(arg1, arg2) -> -floor(arg1/arg2)
      case "mod" algorithm
        exp2 := Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.FLOOR,
          args        = {Expression.MULTARY({arg1}, {arg2}, mulOp)},          // arg1/arg2
          variability = Prefixes.variabilityMax(Expression.variability(arg1), Expression.variability(arg2)),
          purity      = NFPrefixes.Purity.PURE
        ));                                                                   // floor(arg1/arg2)
        ret2 := Expression.negate(exp2);                                      // -floor(arg1/arg2)
      then (Expression.REAL(1), ret2);

      // d/darg1 rem(arg1, arg2) -> 1
      // d/darg2 rem(arg1, arg2) -> -div(arg1, arg2)
      case "rem" algorithm
        exp2 := Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.DIV_REAL,
          args        = {arg1, arg2},
          variability = Prefixes.variabilityMax(Expression.variability(arg1), Expression.variability(arg2)),
          purity      = NFPrefixes.Purity.PURE
        ));                                                                   // div(arg1, arg2)
        ret2 := Expression.negate(exp2);                                      // -div(arg1, arg2)
      then (Expression.REAL(1), ret2);

      // d/darg1 atan2(arg1, arg2) ->  arg2/(arg1^2+arg2^2)
      // d/darg2 atan2(arg1, arg2) -> -arg1/(arg1^2+arg2^2)
      case "atan2" algorithm
        exp1 := Expression.BINARY(arg1, powOp, Expression.REAL(2.0));         // arg1^2
        exp2 := Expression.BINARY(arg2, powOp, Expression.REAL(2.0));         // arg2^2
        exp1 := Expression.MULTARY({exp1, exp2}, {}, addOp);                  // arg1^2+arg2^2
        ret1 := Expression.MULTARY({arg2}, {exp1}, mulOp);                    //  arg2/(arg1^2+arg2^2)
        ret2 := Expression.MULTARY({Expression.negate(arg1)}, {exp1}, mulOp); // -arg1/(arg1^2+arg2^2)
      then (ret1, ret2);

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + name});
      then fail();
    end match;
  end differentiateBuiltinCall2Arg;

  function addDiffInfo
    "adds differentiation info to a pre-defined derivative function
    ToDo: do this generally when creating the function tree instead.
    Current approach only works if differentiated in the proper order."
    input Function func;
    input output Function der_func;
    input UnorderedMap<String, Boolean> interface_map;
    input output DifferentiationArguments diffArguments;
  protected
    UnorderedSet<InstNode> diffInfo;
  algorithm
    // a generated derivative is in the function tree with its derivatives
    der_func := UnorderedMap.getOrDefault(der_func.path, diffArguments.funcMap, der_func);
    if isSome(der_func.interfaceDiffInfo) then
      return;
    end if;

    // use the previous differentiation info and extend upon it
    diffInfo := match func.interfaceDiffInfo
      case SOME(diffInfo) then UnorderedSet.copy(diffInfo);
      else UnorderedSet.new(InstNode.hash, InstNode.nameEqual);
    end match;

    // the inputs of func that got a derivative input in der_func, see derivativeInputs
    for node in func.inputs loop
      if not UnorderedMap.getOrDefault(InstNode.name(node), interface_map, false) then
        UnorderedSet.add(node, diffInfo);
      end if;
    end for;

    der_func.interfaceDiffInfo  := SOME(diffInfo);

    // add function to function tree
    UnorderedMap.add(der_func.path, der_func, diffArguments.funcMap);
  end addDiffInfo;

  function differentiateFunction
    input Function func;
    output Function der_func;
    input UnorderedMap<String, Boolean> interface_map;
    input output DifferentiationArguments diffArguments;
  algorithm
    der_func := match func
      local
        InstNode node;
        Pointer<Class> cls;
        Class new_cls;
        DifferentiationArguments funcDiffArgs;
        UnorderedMap<ComponentRef, ComponentRef> diff_map = UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
        UnorderedSet<InstNode> diffInfo;
        list<Algorithm> algorithms;
        FunctionDerivative funcDer;
        Function dummy_func;
        CachedData cachedData;
        String der_func_name;
        list<InstNode> inputs, locals, outputs, local_outputs, uninitialized;
        list<Slot> slots;

      case der_func as Function.FUNCTION() algorithm
        node := InstNode.fromHandle(der_func.node);
        InstNode.CLASS_NODE(cls = cls) := node;
        new_cls := match Pointer.access(cls)
          case new_cls as Class.INSTANCED_CLASS() algorithm
            // prepare outputs that become locals
            local_outputs     := list(InstNode.setComponentDirection(NFPrefixes.Direction.NONE, InstNode.fromHandle(lout)) for lout in der_func.outputs);
            local_outputs     := list(InstNode.protect(lout) for lout in local_outputs);

            // prepare differentiation arguments
            funcDiffArgs          := DifferentiationArguments.default();
            funcDiffArgs.diffType := DifferentiationType.FUNCTION;
            funcDiffArgs.funcMap  := diffArguments.funcMap;
            // prepare interface diff info if the function
            diffInfo := match der_func.interfaceDiffInfo
              case SOME(diffInfo) then UnorderedSet.copy(diffInfo);
              else UnorderedSet.new(InstNode.hash, InstNode.nameEqual);
            end match;

            createInterfaceDerivatives(der_func.inputs, interface_map, diff_map,
              SOME(derivativeInputs(der_func.inputs, der_func.inputs, diffInfo)));
            createInterfaceDerivatives(der_func.locals, interface_map, diff_map);
            createInterfaceDerivatives(list(InstNode.fromHandle(o) for o in der_func.outputs), interface_map, diff_map);
            funcDiffArgs.diff_map := SOME(diff_map);

            // differentiate interface arguments
            (inputs, funcDiffArgs)  := differentiateFunctionInterfaceNodes(der_func.inputs, interface_map, diff_map, funcDiffArgs, diffInfo, true);
            (locals, funcDiffArgs)  := differentiateFunctionInterfaceNodes(der_func.locals, interface_map, diff_map, funcDiffArgs, diffInfo, false);
            (outputs, funcDiffArgs) := differentiateFunctionInterfaceNodes(list(InstNode.fromHandle(o) for o in der_func.outputs), interface_map, diff_map, funcDiffArgs, diffInfo, false);

            // update inputs, outputs and locals, add old outputs to locals as they might still be used as temporary variables
            der_func.inputs   := inputs;
            der_func.locals   := List.flatten({der_func.locals, locals, local_outputs});
            der_func.outputs  := list(NFInstNode.NodeHandle.VALUE(o) for o in outputs);
            // also add the new locals to the class
            new_cls.elements := ClassTree.appendComponentsToFlatTree(locals, new_cls.elements);

            // differentiate slots
            (slots, funcDiffArgs) := createSlotDerivatives(der_func.slots, interface_map, der_func.interfaceDiffInfo, diff_map, funcDiffArgs);
            der_func.slots        := listAppend(der_func.slots, slots);

            // create "fake" function with correct interface to have the interface
            // in the case of recursive differentiation (e.g. function calls itself)
            dummy_func      := func;
            node            := InstNode.replaceClass(new_cls, node);
            der_func_name   := NBVariable.FUNCTION_DERIVATIVE_STR + intString(listLength(func.derivatives));
            // A copy of the differentiated function, not an update of it: it
            // needs its own identity, or both nodes publish into one cell and
            // the derivative reads back the function it was derived from.
            node            := InstNode.rename(der_func_name + "." + InstNode.name(node), node);
            node            := InstNode.setDefinition(
              SCodeUtil.setElementName(InstNode.definition(node), InstNode.name(node)), node);
            // create "fake" function from new node, update cache to get correct derivative name
            der_func.path               := AbsynUtil.prefixPath(der_func_name, der_func.path);
            der_func.derivatives        := {};
            der_func.derivedInputs      := {};
            der_func.interfaceDiffInfo  := SOME(diffInfo);
            cachedData                  := CachedData.FUNCTION({der_func}, true, false);
            der_func.node               := NFInstNode.NodeHandle.VALUE(InstNode.newFuncCache(node, cachedData));

            // create fake derivative
            funcDer := FunctionDerivative.FUNCTION_DER(
              derivativeFn          = InstNode.identityCell(InstNode.fromHandle(der_func.node)),
              derivedFn             = InstNode.identityCell(InstNode.fromHandle(dummy_func.node)),
              order                 = Expression.INTEGER(1),
              conditions            = FunctionDerivative.conditionsFromMap(interface_map),
              lowerOrderDerivatives = {}  // possibly needs updating
            );

            // add fake derivative to function tree
            dummy_func.derivatives := funcDer :: dummy_func.derivatives;
            UnorderedMap.add(dummy_func.path, dummy_func, funcDiffArgs.funcMap);

            // differentiate function statements (if there are any. empty for function pointer arguments)
            funcDiffArgs := match new_cls.sections
              local
                Sections sections;
              case sections as Sections.SECTIONS() algorithm
                try
                  (algorithms, funcDiffArgs) := List.mapFold(sections.algorithms, differentiateAlgorithm, funcDiffArgs);
                else
                  // remove the fake derivative, it has the undifferentiated body
                  UnorderedMap.add(func.path, func, funcDiffArgs.funcMap);
                  fail();
                end try;

                // add them to new node
                sections.algorithms := algorithms;
                new_cls.sections    := sections;
              then funcDiffArgs;
              else funcDiffArgs;
            end match;

            // update the class pointer in place; the fake node created above for
            // recursive differentiation shares it and reaches codegen via the cache
            InstNode.CLASS_NODE(cls = cls) := node;
            Pointer.update(cls, new_cls);
            der_func.derivatives        := {};
            der_func.derivedInputs      := {};
            der_func.interfaceDiffInfo  := SOME(diffInfo);
            cachedData                  := CachedData.FUNCTION({der_func}, true, false);
            der_func.node               := NFInstNode.NodeHandle.VALUE(InstNode.newFuncCache(node, cachedData));

            // check the generated body for use-before-assign and initialize
            // variables not provably assigned (the frontend check is skipped here)
            uninitialized := Function.checkUseBeforeAssignGenerated(der_func);
            if not listEmpty(uninitialized) then
              new_cls.sections := Function.initializeUninitialized(new_cls.sections, uninitialized, AbsynUtil.pathString(der_func.path));
              InstNode.CLASS_NODE(cls = cls) := node;
              Pointer.update(cls, new_cls);
            end if;

            // save the function tree
            diffArguments.funcMap := funcDiffArgs.funcMap;
          then new_cls;

          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for class " + Class.toFlatString(Pointer.access(cls), InstNode.fromHandle(func.node)) + "."});
          then fail();
        end match;

        // add function to function tree
        UnorderedMap.add(der_func.path, der_func, diffArguments.funcMap);
        // add new function as derivative to original function
        funcDer := FunctionDerivative.FUNCTION_DER(
          derivativeFn          = InstNode.identityCell(InstNode.fromHandle(der_func.node)),
          derivedFn             = InstNode.identityCell(InstNode.fromHandle(func.node)),
          order                 = Expression.INTEGER(1),
          conditions            = FunctionDerivative.conditionsFromMap(interface_map),
          lowerOrderDerivatives = {}  // possibly needs updating
        );
        func.derivatives := List.appendElt(funcDer, func.derivatives);
        UnorderedMap.add(func.path, func, diffArguments.funcMap);
      then der_func;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for uninstantiated function " + Function.signatureString(func) + "."});
      then fail();
    end match;
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      print("\n[BEFORE] " + Function.toFlatString(func) + "\n");
      print("\n[AFTER ] " + Function.toFlatString(der_func) + "\n\n");
    end if;
  end differentiateFunction;

  function differentiateFunctionInterfaceNodes
    "differentiates function interface nodes (inputs, outputs, locals) and
    adds them to the diff_map used for differentiation. Also returns the new
    interface node lists for the differentiated function.
    Note1: outputs only have the differentiated and not the original interface nodes
    Note2: for derivatives of higher orders skip the previously differentiated interface nodes"
    input output list<InstNode> interface_nodes;
    input UnorderedMap<String, Boolean> interface_map;
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    input output DifferentiationArguments diffArgs;
    input UnorderedSet<InstNode> diffInfo;
    input Boolean keepOld;
  protected
    list<InstNode> new_nodes;
    InstNode d_node;
  algorithm
    new_nodes := if keepOld then listReverse(interface_nodes) else {};
    for node in interface_nodes loop
      // check if its part of the interface
      if not UnorderedMap.contains(InstNode.name(node), interface_map) then
        // check if derivative of higher order skips this
        if not UnorderedSet.contains(node, diffInfo) then
          (d_node, diffArgs) := differentiateFunctionInterfaceNode(node, diff_map, diffArgs);
          new_nodes := d_node :: new_nodes;
          // add to skipped nodes if differentiated again because the derivative now already exists
          UnorderedSet.add(node, diffInfo);
        else
        end if;
      end if;
    end for;
    interface_nodes := listReverse(new_nodes);
  end differentiateFunctionInterfaceNodes;

  function differentiateFunctionInterfaceNode
    input InstNode node;
    output InstNode d_node;
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    input output DifferentiationArguments diffArgs;
  protected
    ComponentRef cref, diff_cref;
    Component comp;
    Binding binding;
    Function func, d_func;
  algorithm
    cref := ComponentRef.fromNode(node, InstNode.getType(node));
      diff_cref := UnorderedMap.getSafe(cref, diff_map, sourceInfo());
      diff_cref := match diff_cref
        case ComponentRef.CREF() guard InstNode.isComponent(ComponentRef.node(diff_cref)) algorithm
          d_node := ComponentRef.node(diff_cref);
          // differentiate bindings
          comp := InstNode.component(d_node);
          comp := match comp
            case comp as Component.COMPONENT() algorithm
              (binding, diffArgs) := differentiateBinding(comp.binding, diffArgs);
              comp.binding := binding;
            then comp;
            else comp;
          end match;
          d_node := InstNode.replaceComponent(comp, d_node);
          diff_cref.node := ComponentRef.storeNode(d_node, update = true);
        then diff_cref;
        else diff_cref;
      end match;

      // if the node is a function, its a function pointer argument
      if InstNode.isFunction(node) then
        func := listHead(Function.getCachedFuncs(node));
        (d_func, diffArgs) := differentiateFunction(func, UnorderedMap.new<Boolean>(stringHashDjb2, stringEqual), diffArgs);
      end if;

      d_node := ComponentRef.node(diff_cref);
  end differentiateFunctionInterfaceNode;

  function derivativeInputs<T>
    "Maps the name of each input that an earlier derivative already
    differentiated to the element of values at the position of its derivative
    input. These inputs are in diffInfo. Their derivative inputs are the last
    inputs, in the same order (MLS 3.7, section 12.7.1)."
    input list<InstNode> inputs;
    input list<T> values "one for each input";
    input UnorderedSet<InstNode> diffInfo;
    output UnorderedMap<String, T> map;
  protected
    list<InstNode> diff_inputs = list(i for i guard UnorderedSet.contains(i, diffInfo) in inputs);
  algorithm
    map := UnorderedMap.fromLists(list(InstNode.name(i) for i in diff_inputs),
      List.lastN(values, listLength(diff_inputs)), stringHashDjb2, stringEqual);
  end derivativeInputs;

  function derivativeInputArgument
    "Returns the argument of the derivative input of an input that an earlier
    derivative already differentiated."
    input InstNode inp;
    input list<tuple<Expression, InstNode>> arguments_inputs;
    input UnorderedSet<InstNode> diffInfo;
    output Option<Expression> der_arg;
  protected
    list<Expression> args;
    list<InstNode> inputs;
  algorithm
    (args, inputs) := List.unzip(arguments_inputs);
    der_arg := UnorderedMap.get(InstNode.name(inp), derivativeInputs(inputs, args, diffInfo));
  end derivativeInputArgument;

  function isDerivativeOf
    "Returns true if der_arg is the derivative of arg."
    input Expression der_arg;
    input Expression arg;
    input DifferentiationArguments diffArguments;
    output Boolean b;
  protected
    Expression diff_arg;
  algorithm
    b := match diffArguments.diffType
      // the arguments of a call made by time differentiation are x and der(x)
      case DifferentiationType.TIME then true;
      case DifferentiationType.FUNCTION algorithm
        (diff_arg, _) := differentiateExpression(arg, diffArguments);
      then Expression.isEqual(SimplifyExp.simplify(diff_arg), SimplifyExp.simplify(der_arg));
      else false;
    end match;
  end isDerivativeOf;

  function isGeneratedDerivative
    input FunctionDerivative fnDer;
    output Boolean b = StringUtil.startsWith(InstNode.name(InstNode.borrow(fnDer.derivativeFn)), NBVariable.FUNCTION_DERIVATIVE_STR);
  end isGeneratedDerivative;

  function isHomogeneousDerivative
    "Returns false if the derivative function is not zero for zero derivative inputs. It then has the
    time derivative of a noDerivative input, e.g. cross(R.w, v) in Frames.Internal.resolve1_der,
    and is not a partial derivative."
    input FunctionDerivative fnDer;
    input Function func "the differentiated function";
    output Boolean b;
  protected
    Function der_func = listHead(Function.getCachedFuncs(InstNode.borrow(fnDer.derivativeFn)));
    Integer numInputs = listLength(func.inputs);
    UnorderedSet<String> zeros, nonzeros;
  algorithm
    if Function.isExternal(der_func) or listLength(der_func.inputs) < numInputs or not hasRealNoDerivativeInput(fnDer, func) then
      b := true;
      return;
    end if;
    zeros := UnorderedSet.fromList(list(InstNode.name(inp) for inp in List.stripN(der_func.inputs, numInputs)), stringHashDjb2, stringEqual);
    nonzeros := UnorderedSet.new(stringHashDjb2, stringEqual);
    collectZeroAssignments(Function.getBody(der_func), zeros, nonzeros);
    b := not List.any(list(InstNode.name(InstNode.fromHandle(o)) for o in der_func.outputs), function UnorderedSet.contains(set = nonzeros));
  end isHomogeneousDerivative;

  function hasRealNoDerivativeInput
    input FunctionDerivative fnDer;
    input Function func;
    output Boolean b = false;
  protected
    String name;
    NFFunctionDerivative.Condition cond;
  algorithm
    for condition in fnDer.conditions loop
      (_, name, cond) := condition;
      if cond == NFFunctionDerivative.Condition.NO_DERIVATIVE then
        for inp in func.inputs loop
          if InstNode.name(inp) == name and isRealOrRecordType(InstNode.getType(inp)) then
            b := true;
            return;
          end if;
        end for;
      end if;
    end for;
  end hasRealNoDerivativeInput;

  function collectZeroAssignments
    "Sorts the assigned variables into the ones that are zero if the variables in zeros are zero, and the other ones."
    input list<Statement> stmts;
    input UnorderedSet<String> zeros;
    input UnorderedSet<String> nonzeros;
  algorithm
    for stmt in stmts loop
      () := match stmt
        case Statement.ASSIGNMENT() algorithm
          if not isZeroDerivative(Expression.map(stmt.rhs, function replaceZero(zeros = zeros, nonzeros = nonzeros))) then
            for cref in UnorderedSet.toList(Expression.extractCrefs(stmt.lhs)) loop
              UnorderedSet.add(ComponentRef.firstName(ComponentRef.last(cref)), nonzeros);
            end for;
          elseif Expression.isCref(stmt.lhs) then
            UnorderedSet.add(ComponentRef.firstName(ComponentRef.last(Expression.toCref(stmt.lhs))), zeros);
          end if;
        then ();
        case Statement.IF() algorithm
          for branch in stmt.branches loop
            collectZeroAssignments(Util.tuple22(branch), zeros, nonzeros);
          end for;
        then ();
        case Statement.FOR() algorithm
          collectZeroAssignments(stmt.body, zeros, nonzeros);
        then ();
        case Statement.WHILE() algorithm
          collectZeroAssignments(stmt.body, zeros, nonzeros);
        then ();
        else ();
      end match;
    end for;
  end collectZeroAssignments;

  function replaceZero
    input output Expression exp;
    input UnorderedSet<String> zeros;
    input UnorderedSet<String> nonzeros;
  algorithm
    exp := match exp
      local
        String name;
      case Expression.CREF() algorithm
        name := ComponentRef.firstName(ComponentRef.last(exp.cref));
      then if UnorderedSet.contains(name, zeros) and not UnorderedSet.contains(name, nonzeros) then makeZero(exp.ty) else exp;
      else exp;
    end match;
  end replaceZero;

  function hasZeroDerivatives
    "Returns true if fnDer has a zero derivative condition for each name."
    input FunctionDerivative fnDer;
    input list<String> names;
    output Boolean b = true;
  protected
    String name;
    NFFunctionDerivative.Condition cond;
    Boolean found;
  algorithm
    for n in names loop
      found := false;
      for condition in fnDer.conditions loop
        (_, name, cond) := condition;
        if name == n and cond == NFFunctionDerivative.Condition.ZERO_DERIVATIVE then
          found := true;
        end if;
      end for;
      if not found then
        b := false;
        return;
      end if;
    end for;
  end hasZeroDerivatives;

  function createInterfaceDerivatives
    input list<InstNode> interface_nodes;
    input UnorderedMap<String, Boolean> interface_map;
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    input Option<UnorderedMap<String, InstNode>> derivative_inputs = NONE() "see derivativeInputs";
  protected
    ComponentRef cref;
    Option<InstNode> der_node;
    UnorderedMap<String, InstNode> der_map;

    function addCref
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    protected
      ComponentRef diff_cref;
      list<ComponentRef> children;
    algorithm
      diff_cref := BVariable.makeFDerVar(cref);
      UnorderedMap.add(cref, diff_cref, diff_map);

      children := ComponentRef.getRecordChildren(cref);
      for child in children loop
        addCref(child, diff_map);
      end for;
    end addCref;

    function addDerivativeInputCref
      input ComponentRef cref;
      input ComponentRef diff_cref;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    algorithm
      UnorderedMap.add(cref, diff_cref, diff_map);
      for children in List.zip(ComponentRef.getRecordChildren(cref), ComponentRef.getRecordChildren(diff_cref)) loop
        addDerivativeInputCref(Util.tuple21(children), Util.tuple22(children), diff_map);
      end for;
    end addDerivativeInputCref;
  algorithm
    for node in interface_nodes loop
      if not UnorderedMap.contains(InstNode.name(node), interface_map) then
        cref := ComponentRef.fromNode(node, InstNode.getType(node));
        der_node := match derivative_inputs
          case SOME(der_map) then UnorderedMap.get(InstNode.name(node), der_map);
          else NONE();
        end match;
        if isSome(der_node) then
          addDerivativeInputCref(cref, ComponentRef.fromNode(Util.getOption(der_node), InstNode.getType(Util.getOption(der_node))), diff_map);
        else
          addCref(cref, diff_map);
        end if;
      end if;
    end for;
  end createInterfaceDerivatives;

  function createSlotDerivatives
    input list<Slot> slots;
    output list<Slot> new_slots = {};
    input UnorderedMap<String, Boolean> interface_map;
    input Option<UnorderedSet<InstNode>> diffInfo "inputs that already have a derivative input";
    input UnorderedMap<ComponentRef, ComponentRef> diff_map;
    input output DifferentiationArguments diffArgs;
  protected
    InstNode d_node;
    Integer local_index = listLength(slots) + 1;
  algorithm
    for slot in slots loop
      if not (UnorderedMap.contains(InstNode.name(slot.node), interface_map)
          or Util.applyOptionOrDefault(diffInfo, function UnorderedSet.contains(key = slot.node), false)) then
        (d_node, diffArgs) := differentiateFunctionInterfaceNode(slot.node, diff_map, diffArgs);
        slot.node := d_node;
        slot.index := local_index;
        new_slots := slot :: new_slots;
        local_index := local_index + 1;
      end if;
    end for;
    new_slots := listReverse(new_slots);
  end createSlotDerivatives;

  function resolvePartialDerivatives
    input output Function func;
    input UnorderedMap<Path, Function> funcMap;
  protected
    Function der_func;
    InstNode node;
    Pointer<Class> cls, tmp_cls;
    Class new_cls, wrap_cls;
    Sections sections;
    UnorderedMap<ComponentRef, ComponentRef> diff_map = UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<String, Boolean> interface_map;
    DifferentiationArguments diffArgs = DifferentiationArguments.default();
    UnorderedSet<InstNode> diffInfo;
    list<Algorithm> algorithms;
    CachedData cachedData;
    ComponentRef diffCref;
    list<InstNode> locals, outputs, local_outputs;
    Boolean changed = false;

  algorithm
    func := match func
      case der_func as Function.FUNCTION() algorithm
        InstNode.CLASS_NODE(cls = cls) := InstNode.fromHandle(der_func.node);
        wrap_cls := Pointer.access(cls);
        new_cls := match wrap_cls
          case wrap_cls as Class.TYPED_DERIVED(baseClass = node as InstNode.CLASS_NODE(cls = tmp_cls)) algorithm
            new_cls :=  match Pointer.access(tmp_cls)
              case new_cls as Class.INSTANCED_CLASS(sections = sections as Sections.SECTIONS(algorithms = algorithms)) algorithm
                // prepare differentiation arguments
                diffArgs.diffType     := DifferentiationType.FUNCTION;
                diffArgs.funcMap      := funcMap;
                // prepare interface diff info if the function
                diffInfo := match der_func.interfaceDiffInfo
                  case SOME(diffInfo) then UnorderedSet.copy(diffInfo);
                  else UnorderedSet.new(InstNode.hash, InstNode.nameEqual);
                end match;

                interface_map := UnorderedMap.fromLists(list(InstNode.name(var) for var in der_func.inputs), List.fill(false, listLength(der_func.inputs)), stringHashDjb2, stringEqual);

                // add all differentiated inputs to the interface map
                for var in List.getAtIndexLst(der_func.inputs, der_func.derivedInputs) loop
                  UnorderedMap.remove(InstNode.name(var), interface_map);

                  // prepare outputs that become locals
                  local_outputs     := list(InstNode.setComponentDirection(NFPrefixes.Direction.NONE, InstNode.fromHandle(node)) for node in der_func.outputs);
                  local_outputs     := list(InstNode.protect(node) for node in local_outputs);

                  // differentiate interface arguments
                  createInterfaceDerivatives({var}, interface_map, diff_map);
                  createInterfaceDerivatives(der_func.locals, interface_map, diff_map);
                  createInterfaceDerivatives(list(InstNode.fromHandle(o) for o in der_func.outputs), interface_map, diff_map);
                  diffArgs.diff_map   := SOME(diff_map);

                  (locals, diffArgs)  := differentiateFunctionInterfaceNodes(der_func.locals, interface_map, diff_map, diffArgs, diffInfo, true);
                  (outputs, diffArgs) := differentiateFunctionInterfaceNodes(list(InstNode.fromHandle(o) for o in der_func.outputs), interface_map, diff_map, diffArgs, diffInfo, false);

                  diffCref                    := UnorderedMap.getSafe(ComponentRef.fromNode(var, InstNode.getType(var)), diff_map, sourceInfo());
                  der_func.locals             := listAppend(locals, local_outputs);
                  der_func.outputs            := list(NFInstNode.NodeHandle.VALUE(o) for o in outputs);
                  der_func.interfaceDiffInfo  := SOME(diffInfo);

                  // differentiate function statements
                  (algorithms, diffArgs) := List.mapFold(algorithms, differentiateAlgorithm, diffArgs);
                  algorithms := Algorithm.mapExpList(algorithms, function Replacements.single(old = Expression.fromCref(diffCref), new = Expression.makeOne(ComponentRef.getSubscriptedType(diffCref))));

                  UnorderedMap.add(InstNode.name(var), false, interface_map);
                end for;

                // add them to new node
                sections.algorithms         := algorithms;
                new_cls.sections            := sections;
                new_cls.ty                  := wrap_cls.ty;
                new_cls.restriction         := wrap_cls.restriction;
                node.cls                    := Pointer.create(new_cls);
                der_func.derivatives        := {};
                der_func.derivedInputs      := {};
                der_func.interfaceDiffInfo  := SOME(diffInfo);
                cachedData                  := CachedData.FUNCTION({der_func}, true, false);
                der_func.node               := NFInstNode.NodeHandle.VALUE(InstNode.newFuncCache(node, cachedData));


                changed := true;
              then new_cls;

              else wrap_cls;
            end match;
          then new_cls;
          else wrap_cls;
        end match;

        if changed then
          if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
            print("\n[BEFORE] " + Function.toFlatString(func) + "\n");
            print("\n[AFTER ] " + Function.toFlatString(der_func) + "\n\n");
          end if;
          UnorderedMap.add(der_func.path, der_func, funcMap);
        end if;
      then der_func;

      else func;
    end match;
  end resolvePartialDerivatives;

  function differentiateAlgorithm
    input output Algorithm alg;
    input output DifferentiationArguments diffArguments;
  protected
    list<list<Statement>> statements;
    list<Statement> statements_flat;
    list<ComponentRef> inputs, outputs;
    UnorderedSet<Statement> diffInfo;
  algorithm
    // store which statements are differentiated so they wont be differentiated again
    diffInfo := match alg.stmtDiffInfo
      case SOME(diffInfo) then UnorderedSet.copy(diffInfo);
      else UnorderedSet.new(Statement.hash, Statement.isEqual);
    end match;

    // differentiate the statements
    (statements, diffArguments) := List.mapFold(alg.statements, function differentiateStatement(diffInfo = diffInfo), diffArguments);

    // add all original statements to the set of statements that should not be differentiated
    for stmt in alg.statements loop
      UnorderedSet.add(stmt, diffInfo);
    end for;

    statements_flat := List.flatten(statements);
    (inputs, outputs) := Algorithm.getInputsOutputs(statements_flat);
    alg := Algorithm.ALGORITHM(statements_flat, inputs, outputs, SOME(diffInfo), alg.scope, alg.source);
  end differentiateAlgorithm;

  function wildIfNotCref
    "replaces direct non-cref tuple elements by a wildcard"
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.TUPLE()
      then Expression.TUPLE(exp.ty, list(if Expression.isCref(e) then e else Expression.CREF(Expression.typeOf(e), ComponentRef.WILD()) for e in exp.elements));
      else exp;
    end match;
  end wildIfNotCref;

  function differentiateStatement
    input Statement stmt;
    input UnorderedSet<Statement> diffInfo;
    output list<Statement> diff_stmts "two statements for 'Real' assignments (diff; original) and else one";
    input output DifferentiationArguments diffArguments;
  algorithm
    diff_stmts := match stmt
      local
        Statement diff_stmt;
        Expression exp, lhs, rhs;
        list<Statement> branch_stmts_flat;
        list<list<Statement>> branch_stmts;
        list<tuple<Expression, list<Statement>>> branches = {};
        Boolean isReverse = isSome(diffArguments.adjoint_map);

      // 0. do not differentiate if it already exists differentiated due to previous differentiation
      case _ guard(UnorderedSet.contains(stmt, diffInfo)) then {stmt};

      // I. differentiate 'Real' assignment and return differentiated and original statement
      case diff_stmt as Statement.ASSIGNMENT() guard(Type.isReal(Type.arrayElementType(Expression.typeOf(diff_stmt.lhs)))) algorithm
        // In reverse mode the assignment LHS is the destination; traverse it without
        // collecting into adjoint_map to avoid artificial self-contributions.
        (lhs, diffArguments) := differentiateExpression(diff_stmt.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(diff_stmt.rhs, diffArguments);
        diff_stmt.lhs := lhs;
        diff_stmt.rhs := SimplifyExp.simplifyDump(rhs, true, getInstanceName());
      then if isReverse then {diff_stmt} else {diff_stmt, stmt};

      // I-b. differentiate record-type assignment from a function call or of a record
      // e.g. f := Helmholtz(d, T) or r := R(x^2, i) where f and r are records — propagate seeds through
      // the called function so the derivative record gets populated correctly.
      // Without this, the derivative variable is left zero-initialised and the
      // analytical Jacobian for any NLS that calls the outer function is wrong.
      case diff_stmt as Statement.ASSIGNMENT() guard(
        Type.isComplex(Expression.typeOf(diff_stmt.lhs)) and
        (Expression.isCall(diff_stmt.rhs) or Type.isRecord(Expression.typeOf(diff_stmt.lhs)))
      ) algorithm
        (lhs, diffArguments) := differentiateExpression(diff_stmt.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(diff_stmt.rhs, diffArguments);
        diff_stmt.lhs := lhs;
        diff_stmt.rhs := SimplifyExp.simplifyDump(rhs, true, getInstanceName());
      then if isReverse then {diff_stmt} else {diff_stmt, stmt};

      // I-c. differentiate tuple assignment from a function call
      // (a, b) := f(x) -> (a', b') := f'(x, x')
      case diff_stmt as Statement.ASSIGNMENT(lhs = Expression.TUPLE()) guard(Expression.isCall(diff_stmt.rhs)) algorithm
        (lhs, diffArguments) := differentiateExpression(diff_stmt.lhs, diffArguments);
        (rhs, diffArguments) := differentiateExpression(diff_stmt.rhs, diffArguments);
        // outputs without a derivative variable (e.g. Integer) are ignored
        diff_stmt.lhs := wildIfNotCref(lhs);
        diff_stmt.rhs := SimplifyExp.simplifyDump(rhs, true, getInstanceName());
      then if isReverse then {diff_stmt} else {diff_stmt, stmt};

      // II. delegate differentiation to body and only return differentiated statement
      case diff_stmt as Statement.FOR() algorithm
        (branch_stmts, diffArguments) := List.mapFold(diff_stmt.body, function differentiateStatement(diffInfo = diffInfo), diffArguments);
        diff_stmt.body := List.flatten(branch_stmts);
      then {diff_stmt};

      case diff_stmt as Statement.WHILE() algorithm
        (branch_stmts, diffArguments) := List.mapFold(diff_stmt.body, function differentiateStatement(diffInfo = diffInfo), diffArguments);
        diff_stmt.body := List.flatten(branch_stmts);
      then {diff_stmt};

      case diff_stmt as Statement.IF() algorithm
        for branch in diff_stmt.branches loop
          (exp, branch_stmts_flat) := branch;
          (branch_stmts, diffArguments) := List.mapFold(branch_stmts_flat, function differentiateStatement(diffInfo = diffInfo), diffArguments);
          branches := (exp, List.flatten(branch_stmts)) :: branches;
        end for;
        diff_stmt.branches := listReverse(branches);
      then {diff_stmt};

      case diff_stmt as Statement.WHEN() algorithm
        for branch in diff_stmt.branches loop
          (exp, branch_stmts_flat) := branch;
          (branch_stmts, diffArguments) := List.mapFold(branch_stmts_flat, function differentiateStatement(diffInfo = diffInfo), diffArguments);
          branches := (exp, List.flatten(branch_stmts)) :: branches;
        end for;
        diff_stmt.branches := listReverse(branches);
      then {diff_stmt};

      // III. assignments of non-Real are not differentiated, as well as empty statements
      case Statement.ASSIGNMENT()           then {stmt};
      case Statement.FUNCTION_ARRAY_INIT()  then {stmt};
      case Statement.ASSERT()               then {stmt};
      case Statement.TERMINATE()            then {stmt};
      case Statement.NORETCALL()            then {stmt};
      case Statement.RETURN()               then {stmt};
      case Statement.BREAK()                then {stmt};

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:" + Statement.toString(stmt)});
      then fail();
    end match;
  end differentiateStatement;

  function reverseForRange
    "Reverse a for-loop range for adjoint sweeps:
       start[:step]:stop  ->  stop[:-step]:start
     If no step is given, use -1 by default (typical forward loops like 1:N)."
    input Option<Expression> rangeIn;
    output Option<Expression> rangeOut;
  protected
    Expression startExp, stopExp, stepExp;
  algorithm
    rangeOut := match rangeIn
      case SOME(Expression.RANGE(start = startExp, step = SOME(stepExp), stop = stopExp))
        then SOME(Expression.makeRange(stopExp, SOME(Expression.negate(stepExp)), startExp));

      case SOME(Expression.RANGE(start = startExp, step = NONE(), stop = stopExp))
        then SOME(Expression.makeRange(stopExp, SOME(Expression.INTEGER(-1)), startExp));

      else rangeIn;
    end match;
  end reverseForRange;

  function reverseEquationIterator
    "Reverse all iterator ranges of an equation iterator for reverse sweeps."
    input NBEquation.Iterator iterIn;
    output NBEquation.Iterator iterOut;
  protected
    list<ComponentRef> names;
    list<Expression> ranges;
    list<Option<NBEquation.Iterator>> maps;
    list<Expression> revRanges = {};
    Option<Expression> o_range;
  algorithm
    (names, ranges, maps) := NBEquation.Iterator.getFrames(iterIn);
    for range in ranges loop
      o_range := reverseForRange(SOME(range));
      revRanges := Util.getOption(o_range) :: revRanges;
    end for;
    iterOut := NBEquation.Iterator.fromFrames(List.zip3(names, listReverse(revRanges), maps));
  end reverseEquationIterator;

  function bothZero
    "true if both derivatives of a product or quotient are zero, then the derivative is zero as well
    (keeps the operands out of it, they would make it look nonlinear)"
    input Expression diffExp1;
    input Expression diffExp2;
    input Operator operator;
    output Boolean b = isZeroDerivative(diffExp1) and isZeroDerivative(diffExp2)
                       and (not Type.isArray(Operator.typeOf(operator)) or Type.hasKnownSize(Operator.typeOf(operator)));
  end bothZero;

  function isRealOrRecord
    input Expression exp;
    output Boolean b = isRealOrRecordType(Expression.typeOf(exp));
  end isRealOrRecord;

  function isRealOrRecordType
    input Type ty;
    output Boolean b;
  protected
    Type el_ty = Type.arrayElementType(ty);
  algorithm
    b := Type.isReal(el_ty) or Type.isRecord(el_ty);
  end isRealOrRecordType;

  function isZeroDerivative
    "zero after simplification, e.g. a subscripted array of zeros"
    input Expression exp;
    output Boolean b = Expression.isZero(exp) or Expression.isZero(SimplifyExp.simplify(exp));
  end isZeroDerivative;

  function differentiateBinary
    "Some of this is depcreated because of Expression.MULTARY().
    Will always try to convert to MULTARY whenever possible. (commutativity)"
    input output Expression exp "Has to be Expression.BINARY()";
    input output DifferentiationArguments diffArguments;
  algorithm
    if Flags.isSet(Flags.DEBUG_ADJOINT) then
      print("differentiateBinary: " + Expression.toString(exp) + "\n");
    end if;
    (exp, diffArguments) := match exp
      local
        Expression exp1, exp2, diffExp1, diffExp2, e1, e2, e3, res;
        Operator operator, addOp, mulOp, powOp, divOp;
        Operator.SizeClassification sizeClass, powSizeClass;
        Expression current_grad = diffArguments.current_grad;
        // Local reverse grads (to assign before recursing)
        Expression grad_exp1, grad_exp2, denom2, numUF;
        Boolean isVec1, isVec2, isMat1, isMat2;
        Type ty1, ty2;
        Integer r1, r2;
        list<Integer> dim1, dim2;
        Boolean isReverse = isSome(diffArguments.adjoint_map);

      // Addition calculations (ADD, ADD_EW, ...)
      // (f + g)' = f' + g'
      // Adjoint rule: ∂(f + g)/∂f = 1, ∂(f + g)/∂g = 1
      // diffArguments.current_grad = ∂Out/∂(f + g) * ∂(f + g)/∂f = current_grad * 1 = current_grad
      case Expression.BINARY(exp1 = exp1, operator = operator, exp2 = exp2)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.ADDITION)
        algorithm
          //current_grad := diffArguments.current_grad;

          //diffArguments.current_grad := current_grad; // not needed, but for clarity
          (diffExp1, diffArguments) := differentiateExpression(exp1, diffArguments);

          //diffArguments.current_grad := current_grad; // not needed, but for clarity
          (diffExp2, diffArguments) := differentiateExpression(exp2, diffArguments);

          //diffArguments.current_grad := current_grad;
      then (Expression.MULTARY({diffExp1, diffExp2}, {}, operator), diffArguments);

      // Subtraction calculations (SUB, SUB_EW, ...)
      // (f - g)' = f' - g'
      // ∂(f - g)/∂f = 1, ∂(f - g)/∂g = -1
      case Expression.BINARY(exp1 = exp1, operator = operator, exp2 = exp2)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.SUBTRACTION)
        algorithm
          current_grad := diffArguments.current_grad;

          // differentiate first argument
          //diffArguments.current_grad := current_grad; // not needed, but for clarity
          (diffExp1, diffArguments) := differentiateExpression(exp1, diffArguments);

          // differentiate second argument
          diffArguments.current_grad := Expression.negate(current_grad);
          (diffExp2, diffArguments) := differentiateExpression(exp2, diffArguments);

          diffArguments.current_grad := current_grad;
          // create addition operator from the size classification of original multiplication operator
          (_, sizeClass) := Operator.classify(operator);
          addOp := Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), operator.ty);
      then (Expression.MULTARY({diffExp1}, {diffExp2}, addOp), diffArguments);

      // Multiplication (MUL, MUL_EW, ...)
      // (f * g)' =  f'g + fg'
      // ∂(f * g)/∂f = g, ∂(f * g)/∂g = f
      case Expression.BINARY(exp1 = exp1, operator = operator, exp2 = exp2)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.MULTIPLICATION)
      algorithm
        if isReverse then
          // Upstream gradient
          current_grad := diffArguments.current_grad;

          // Type / rank info
          ty1 := Expression.typeOf(exp1);
          ty2 := Expression.typeOf(exp2);
          r1 := if Type.isArray(ty1) then Type.dimensionCount(ty1) else 0;
          r2 := if Type.isArray(ty2) then Type.dimensionCount(ty2) else 0;
          dim1 := if r1 > 0 then NFDimension.sizes(Type.arrayDims(ty1)) else {};
          dim2 := if r2 > 0 then NFDimension.sizes(Type.arrayDims(ty2)) else {};

          isVec1 := (r1 == 1);
          isVec2 := (r2 == 1);
          isMat1 := (r1 == 2);
          isMat2 := (r2 == 2);

          // Original size classification (kept for forward combination)
          (_, sizeClass) := Operator.classify(operator);
          // Decide shape case
          // Inner product
          if isVec1 and isVec2 and sizeClass == NFOperator.SizeClassification.SCALAR then
            grad_exp1 := Expression.BINARY(
              current_grad,
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.SCALAR_ARRAY),
                operator.ty),
              exp2); // G * y
            grad_exp2 := Expression.BINARY(
              current_grad,
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.SCALAR_ARRAY),
                operator.ty),
              exp1); // G * x
          // outer product
          elseif isMat1 and isMat2 and sizeClass == NFOperator.SizeClassification.MATRIX and listGet(dim1, 1) > 1 and listGet(dim1, 2) == 1 and listGet(dim2, 1) == 1 and listGet(dim2, 2) > 1 then
            grad_exp1 := Expression.BINARY(
              current_grad,
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX),
                operator.ty),
              exp2); // G * y
            grad_exp2 := Expression.BINARY(
              typeTransposeCall(current_grad),
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX),
                operator.ty),
              exp1); // G^T * x
          // Matrix * Vector
          elseif isMat1 and isVec2 then
            grad_exp1 := Expression.BINARY(
              current_grad,
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX),
                operator.ty),
              typeTransposeCall(exp2)); // G * xᵀ
            grad_exp2 := Expression.BINARY(
              typeTransposeCall(exp1),
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX_VECTOR),
                operator.ty),
              current_grad); // Aᵀ * G
          // Vector * Matrix
          elseif isVec1 and isMat2 then
            // grad w.r.t exp1 (x): B * Gᵀ  -> treat Gᵀ via transpose(current_grad)
            grad_exp1 := Expression.BINARY(
              exp2,
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX_VECTOR),
                operator.ty),
              typeTransposeCall(current_grad));    // B * Gᵀ  (shape n)
            // grad w.r.t exp2 (B): xᵀ * G
            grad_exp2 := Expression.BINARY(
              typeTransposeCall(exp1),
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX),
                operator.ty),
              current_grad);                   // xᵀ * G  (outer product)
          // Matrix * Matrix
          elseif isMat1 and isMat2 then
            grad_exp1 := Expression.BINARY(
              current_grad,
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX),
                operator.ty),
              typeTransposeCall(exp2));              // G * Bᵀ
            grad_exp2 := Expression.BINARY(
              typeTransposeCall(exp1),
              Operator.fromClassification(
                (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.MATRIX),
                operator.ty),
              current_grad);                     // Aᵀ * G
          else
            grad_exp1 := Expression.MULTARY({current_grad, exp2}, {}, makeMulFromOperator(operator));
            grad_exp2 := Expression.MULTARY({current_grad, exp1}, {}, makeMulFromOperator(operator));
          end if;

          // Reverse recurse: exp1
          diffArguments.current_grad := grad_exp1;
          (diffExp1, diffArguments) := differentiateExpression(exp1, diffArguments);
          // Reverse recurse: exp2
          diffArguments.current_grad := grad_exp2;
          (diffExp2, diffArguments) := differentiateExpression(exp2, diffArguments);
          // Restore upstream
          diffArguments.current_grad := current_grad;
        else
          // only forward differentiation
          (diffExp1, diffArguments) := differentiateExpression(exp1, diffArguments);
          (diffExp2, diffArguments) := differentiateExpression(exp2, diffArguments);
        end if;
        // Forward derivative assembly: f*g' + f'*g
        sizeClass := Operator.classifyAddition(operator);
        addOp := Operator.fromClassification(
          (NFOperator.MathClassification.ADDITION, sizeClass),
          operator.ty);
      then (if not isReverse and bothZero(diffExp1, diffExp2, operator) then Expression.makeZero(Operator.typeOf(operator))
            else Expression.MULTARY(
              {Expression.BINARY(diffExp1, operator, exp2),       // f'g
                Expression.BINARY(exp1, operator, diffExp2)},     // fg'
              {},
              addOp
            ),
            diffArguments);

      // Division (DIV, DIV_EW, ...)
      // (f / g)' = (f'g - fg') / g^2
      case Expression.BINARY(exp1 = exp1, operator = operator, exp2 = exp2)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.DIVISION)
        algorithm
          powSizeClass := NFOperator.SizeClassification.SCALAR;
          powOp := Operator.fromClassification((NFOperator.MathClassification.POWER, powSizeClass), Type.REAL());
          if isReverse then
            current_grad := diffArguments.current_grad; // upstream gradient
            diffArguments.current_grad := Expression.MULTARY({current_grad}, {exp2}, Operator.fromClassification(
              (NFOperator.MathClassification.MULTIPLICATION, if Type.isArray(Expression.typeOf(current_grad)) then NFOperator.SizeClassification.ARRAY_SCALAR else NFOperator.SizeClassification.SCALAR),
              operator.ty)); // z = f/g going into f
          end if;
          (diffExp1, diffArguments) := differentiateExpression(exp1, diffArguments);
          if isReverse then
            // Reverse local grad for denominator g: G_g = - ( (upstream .* f) / g^2 )
            // Build g^2
            denom2 := Expression.BINARY(exp2, powOp, Expression.REAL(2.0));

            // Build numerator = upstream .* f  with proper size classification
            numUF := Expression.BINARY(current_grad, if Type.isArray(Expression.typeOf(exp1)) then Operator.makeScalarProduct(operator.ty) else Operator.fromClassification(
              (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.SCALAR),
              Type.REAL()), exp1);

            // Divide by g^2 (array/scalar-safe)
            divOp := Operator.fromClassification(
              (NFOperator.MathClassification.DIVISION, NFOperator.SizeClassification.SCALAR),
              Type.REAL());
            diffArguments.current_grad := Expression.negate(
              Expression.BINARY(numUF, divOp, denom2));
          end if;
          (diffExp2, diffArguments) := differentiateExpression(exp2, diffArguments);

          if isReverse then
            // Restore upstream
            diffArguments.current_grad := current_grad;
          end if;
          // create subtraction and multiplication operator from the size classification of original division operator
          (_, sizeClass) := Operator.classify(operator);
          // the frontend treats multiplication equally for element and non-elementwise, but pow needs to have the correct operator
          // the addition in the numerator f'g +/- fg' must be element-wise when the result is an array (same as multiplication case)
          addOp := Operator.fromClassification((NFOperator.MathClassification.ADDITION, Operator.classifyAddition(operator)), operator.ty);
          mulOp := Operator.fromClassification((NFOperator.MathClassification.MULTIPLICATION, sizeClass), operator.ty);
      then (if not isReverse and bothZero(diffExp1, diffExp2, operator) then Expression.makeZero(Operator.typeOf(operator))
            else Expression.MULTARY(
              {Expression.MULTARY(
                {Expression.BINARY(diffExp1, mulOp, exp2)},              // f'g
                {Expression.BINARY(exp1, mulOp, diffExp2)},              // - fg'
                addOp
              )},
              {Expression.BINARY(exp2, powOp, Expression.REAL(2.0))},    // / g^2
              mulOp
            ),
            diffArguments);

      // Power (POW, POW_EW, ...) with base zero
      // (0^r)' = 0
      case Expression.BINARY(exp1 = exp1, operator = operator)
        guard((Operator.getMathClassification(operator) == NFOperator.MathClassification.POWER) and
              Expression.isZero(exp1))
      then (Expression.makeZero(operator.ty), diffArguments);

      // Power (POW, POW_EW, ...) general case
      case Expression.BINARY(exp1 = exp1, operator = operator, exp2 = exp2)
        guard((Operator.getMathClassification(operator) == NFOperator.MathClassification.POWER))
        algorithm
          (_, sizeClass) := Operator.classify(operator);
          addOp := Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), operator.ty);
          current_grad := diffArguments.current_grad; // upstream gradient

          diffArguments.current_grad := Expression.MULTARY({current_grad, exp2, Expression.BINARY(exp1, operator, minusOne(exp2, addOp))}, {}, makePowerMul(operator));
          (diffExp1, diffArguments) := differentiateExpression(exp1, diffArguments);

          diffArguments.current_grad := Expression.MULTARY({current_grad, exp, expLog(exp1)}, {}, makePowerMul(operator));
          (diffExp2, diffArguments) := differentiateExpression(exp2, diffArguments);

          diffArguments.current_grad := current_grad;
          diffExp1 := SimplifyExp.simplifyDump(diffExp1, true, getInstanceName());
          diffExp2 := SimplifyExp.simplifyDump(diffExp2, true, getInstanceName());
          mulOp := makePowerMul(operator);

          res := match (Expression.isZero(diffExp1), Expression.isZero(diffExp2))
            // Power (POW, POW_EW, ...) with constant exponent and constant base
            // (r1^r2)' = 0
            case (true, true) then Expression.makeZero(operator.ty);
            // Power (POW, POW_EW, ...) with constant exponent
            // (x^r)' = r*(x^(r-1))*x'
            case (false, true) then Expression.MULTARY({exp2, Expression.BINARY(exp1, operator, minusOne(exp2, addOp)), diffExp1}, {}, mulOp);
            // Power (POW, POW_EW, ...) with constant base
            // (r^x)'  = r^x*ln(r)*x'
            case (true, false) then Expression.MULTARY({exp, expLog(exp1), diffExp2}, {}, mulOp);
            // Power (POW, POW_EW, ...) regular case
            // (x^y)' = x^(y-1) * (x*ln(x)*y'+(y*x'))
            else algorithm
              // x^(y-1)
              e1 := Expression.BINARY(exp1, operator, minusOne(exp2, addOp));
              // x * ln(x) * y'
              e2 := Expression.MULTARY({exp1, expLog(exp1), diffExp2}, {}, mulOp);
              // y * x'
              e3 := Expression.MULTARY({exp2, diffExp1}, {}, mulOp);
            then Expression.MULTARY({e1, Expression.MULTARY({e2, e3}, {}, addOp)}, {}, mulOp);
          end match;
      then (res, diffArguments);

      // Logical and Comparing operators => just return as is
      case Expression.BINARY(operator = operator)
        guard((Operator.getMathClassification(operator) == NFOperator.MathClassification.LOGICAL) or
              (Operator.getMathClassification(operator) == NFOperator.MathClassification.RELATION))
      then (exp, diffArguments);

      else algorithm
        // maybe add failtrace here and allow failing
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
      then fail();

    end match;
    // simplify?
  end differentiateBinary;

  function differentiateMultary
    "Differentiates a multary expression. Expression.MULTARY()
    Note: these can only contain commutative operators"
    input output Expression exp "Has to be Expression.MULTARY()";
    input output DifferentiationArguments diffArguments;
  protected
    Boolean isReverse = isSome(diffArguments.adjoint_map);
  algorithm
    if Flags.isSet(Flags.DEBUG_ADJOINT) then
      print("differentiateMultary: " + Expression.toString(exp) + "\n");
    end if;
    exp := match exp
      local
        Expression diff_arg, divisor, diff_enumerator, diff_divisor;
        list<Expression> arguments, new_arguments = {};
        list<Expression> inv_arguments, new_inv_arguments = {};
        list<Expression> diff_arguments, diff_inv_arguments;
        Operator operator, addOp, powOp, mulEWOp;
        Operator.SizeClassification sizeClass, powSizeClass;
        Expression current_grad = diffArguments.current_grad, upstream, e_over_f, e_over_g, numProd, denomProd;
        List<Expression> arg_rest;
        Boolean hasArray = false, hasArrayNum;
        Expression local_grad, localUpF, localUpG;
        Integer i;
        Type powTy;

      // Dash calculations (ADD, SUB, ADD_EW, SUB_EW, ...)
      // NOTE: Multary always contains ADDITION
      // (sum(f_i))' = sum(f_i')
      // e.g. (f + g + h - p - q)' = f' + g' + h' - p' - q'
      // Reverse-mode note:
      //  - If an argument is scalar but at least one other argument is an array,
      //    its local upstream must be sum-reduced to a scalar before recursion.
      case Expression.MULTARY(arguments = arguments, inv_arguments = inv_arguments, operator = operator)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.ADDITION)
        algorithm
          if isReverse then
            // Detect if any term is an array (for mixed scalar/array broadcasting)
            hasArray := List.any(arguments, Expression.hasArrayType) or List.any(inv_arguments, Expression.hasArrayType);
          end if;
          // go over addition arguments
          for arg in listReverse(arguments) loop
            if isReverse then
              current_grad := diffArguments.current_grad;
              // For scalar arg in mixed case: sum-reduce upstream to scalar
              if Expression.isScalar(arg) and hasArray then
                diffArguments.current_grad := typeSumCall(current_grad);
              else
                diffArguments.current_grad := current_grad;
              end if;
            end if;

            (diff_arg, diffArguments) := differentiateExpression(arg, diffArguments);

            if isReverse then
              diffArguments.current_grad := current_grad;
            else
              new_arguments := diff_arg :: new_arguments;
            end if;
          end for;
          // go over subtraction arguments
          for arg in listReverse(inv_arguments) loop
            if isReverse then
              current_grad := diffArguments.current_grad;

              local_grad := Expression.negate(current_grad);
              if Expression.isScalar(arg) and hasArray then
                local_grad := typeSumCall(local_grad);
              end if;
              diffArguments.current_grad := local_grad;
            end if;

            (diff_arg, diffArguments) := differentiateExpression(arg, diffArguments);

            if isReverse then
              diffArguments.current_grad := current_grad;
            else
              new_inv_arguments := diff_arg :: new_inv_arguments;
            end if;
          end for;
      then Expression.MULTARY(new_arguments, new_inv_arguments, operator);

      // Dot calculations (MUL, DIV, MUL_EW, DIV_EW, ...)
      // NOTE: Multary always contains MULTIPLICATION
      // no inverse arguments so single product rule:
      // prod(f_i)) = sum((f_i)' * prod(f_k | k <> i))
      // e.g. (fgh)' = f'gh + fg'h + fgh'
      case Expression.MULTARY(arguments = arguments, inv_arguments = {}, operator = operator)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.MULTIPLICATION)
        algorithm
          // create addition operator
          sizeClass := Operator.classifyAddition(operator);
          addOp := Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), operator.ty);
          // the adjoint is handled inside here
          (new_arguments, diffArguments) := differentiateMultaryMultiplicationArgs(arguments, diffArguments, operator);
      then Expression.MULTARY(new_arguments, {}, addOp);

      // Dot calculations (MUL, DIV, MUL_EW, DIV_EW, ...)
      // NOTE: Multary always contains MULTIPLICATION
      // (prod(f_i)) / prod(g_j))'
      // makes use of single product rule:
      // prod(f_i)) = sum((f_i)' * prod(f_k | k <> i))
      // e.g. (abc)' = a'bc + ab'c + abc'
      // and binary division rule
      // (f / g)' = (f'g - g'f) / g^2
      // this is implemented like so:
      // E = (prod arguments) / (prod inv_arguments)
      // dE = Σ_i f_i' * (E / f_i) - Σ_j g_j' * (E / g_j)
      // Reverse mode local grads (used via current_grad):
      //   for f_i: G_i = G * (E / f_i)
      //   for g_j: G_j = -G * (E / g_j)
      // Reverse assumptions:
      //  - Broadcasting only happens in the numerator.
      //  - All denominators are scalar.
      //  - If the numerator is an array then the division by the denominator is elementwise.
      // Sum reduction is needed:
      //  - For scalar f_i in numerator if any other numerator factor is an array.
      //  - For denominator g_j (scalar) if numerator is an array.
      case Expression.MULTARY(arguments = arguments, inv_arguments = inv_arguments, operator = operator)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.MULTIPLICATION
              and (not listEmpty(inv_arguments)) and isReverse)
        algorithm
          (_, sizeClass) := Operator.classify(operator);
          // Determine operators
          Operator.fromClassification(
            (NFOperator.MathClassification.ADDITION, sizeClass),
            operator.ty);
          makeMulFromOperator(operator);

          // Use element-wise mul for reverse local upstream assembly to avoid array*scalar miscodegen
          // when upstream and partial products are arrays.
          // We keep forward terms using mulOp as before.
          mulEWOp := Operator.fromClassification(
            (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.ELEMENT_WISE),
            operator.ty);
          Operator.fromClassification(
            (NFOperator.MathClassification.ADDITION, NFOperator.SizeClassification.ELEMENT_WISE),
            operator.ty);

          // Does the numerator contain any arrays?
          hasArrayNum := List.any(arguments, Expression.hasArrayType);

          numProd := Expression.MULTARY(arguments, {}, operator);
          denomProd := Expression.MULTARY(inv_arguments, {}, operator);

          // Forward derivative term accumulator
          upstream := diffArguments.current_grad;
          // Differentiate numerator factors
          i := 1;
          for f in arguments loop
            // Remove first occurrence of f from numerator list using List.deleteMemberOnTrue
            // this may be an issue if f occurs multiple times
            arg_rest := listDelete(arguments, i);
            e_over_f := Expression.MULTARY(arg_rest, {denomProd}, operator);

            // Reverse local upstream for f: G_f = upstream .* (exp / f)
            localUpF := Expression.MULTARY({upstream, e_over_f}, {}, mulEWOp);

            // If f is scalar but numerator has arrays -> sum-reduce to scalar
            if Expression.isScalar(f) and hasArrayNum then
              localUpF := typeSumCall(localUpF);
            end if;

            // Recurse into f with G_f
            diffArguments.current_grad := localUpF;
            (diff_arg, diffArguments) := differentiateExpression(f, diffArguments);

            // Forward term: f' * (exp / f)
            i := i + 1;
          end for;

          // Differentiate denominator factors
          i := 1;
          powSizeClass := if Expression.hasArrayType(listHead(inv_arguments)) then NFOperator.SizeClassification.ARRAY_SCALAR else NFOperator.SizeClassification.SCALAR;
          Operator.fromClassification((NFOperator.MathClassification.POWER, powSizeClass), Type.REAL());
          for g in inv_arguments loop
            listDelete(inv_arguments, i);
            // exp / g : add one more g to denominator list
            e_over_g := Expression.MULTARY({numProd}, g :: inv_arguments, operator);

            // Reverse local upstream for g: G_g = - upstream .* (exp / g)
            localUpG := Expression.negate(Expression.MULTARY({upstream, e_over_g}, {}, mulEWOp));

            // If numerator has arrays -> sum-reduce scalar denominator upstream
            if hasArrayNum then
              localUpG := typeSumCall(localUpG);
            end if;

            diffArguments.current_grad := localUpG;
            (diff_arg, diffArguments) := differentiateExpression(g, diffArguments);

            // Forward term: - g' * (exp / g)
            Expression.negate(Expression.MULTARY({diff_arg, e_over_g}, {}, mulEWOp));
            i := i + 1;
          end for;
          // Restore upstream gradient
          diffArguments.current_grad := upstream;
      then (Expression.END());

      case Expression.MULTARY(arguments = arguments, inv_arguments = inv_arguments, operator = operator)
        guard(Operator.getMathClassification(operator) == NFOperator.MathClassification.MULTIPLICATION
              and (not listEmpty(inv_arguments)))
        algorithm
          // the frontend treats multiplication equally for elementwise and non-elementwise, but pow needs to have the correct operator
          if not listEmpty(inv_arguments) and Type.isArray(Expression.typeOf(listHead(inv_arguments))) then
            powSizeClass := NFOperator.SizeClassification.ARRAY_SCALAR;
            powTy := operator.ty;
          else
            powSizeClass := NFOperator.SizeClassification.SCALAR;
            powTy := Type.REAL();
          end if;

          // check if the addition size class has to be element wise
          if not listEmpty(arguments) and Type.isArray(Expression.typeOf(listHead(arguments))) then
            sizeClass := NFOperator.SizeClassification.ELEMENT_WISE;
          else
            (_, sizeClass) := Operator.classify(operator);
          end if;

          addOp := Operator.fromClassification((NFOperator.MathClassification.ADDITION, sizeClass), operator.ty);
          powOp := Operator.fromClassification((NFOperator.MathClassification.POWER, powSizeClass), powTy);
          // f'
          (diff_arguments, diffArguments) := differentiateMultaryMultiplicationArgs(arguments, diffArguments, operator);
          diff_enumerator := Expression.MULTARY(diff_arguments, {}, addOp);
          // g'
          (diff_inv_arguments, diffArguments) := differentiateMultaryMultiplicationArgs(inv_arguments, diffArguments, operator);
          diff_divisor := Expression.MULTARY(diff_inv_arguments, {}, addOp);
          // g
          divisor := Expression.MULTARY(inv_arguments, {}, operator);
      then Expression.MULTARY(
              {Expression.MULTARY(
                {Expression.MULTARY(diff_enumerator :: inv_arguments, {}, operator)},   // f'g
                {Expression.MULTARY(diff_divisor :: arguments, {}, operator)},          // -g'f
                addOp
              )},
              {Expression.BINARY(divisor, powOp, Expression.REAL(2.0))},
              operator
           );

      else algorithm
        // maybe add failtrace here and allow failing
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for: " + Expression.toString(exp)});
      then fail();
    end match;
  end differentiateMultary;

  function differentiateMultaryMultiplicationArgs
    "prod_i(f_i)' = sum_i((f_i)' * prod(f_k | k <> i))
    e.g. (fgh)' = f'gh + fg'h + fgh'"
    input list<Expression> arguments;
    output list<Expression> new_arguments = {};
    input output DifferentiationArguments diffArguments;
    input Operator operator;
  protected
    Expression diff_arg, current_grad = diffArguments.current_grad, localUp, restProd;
    Array<List<Expression>> diff_lists = listArray({});
    List<Expression> arg_products = {}, restArgs;
    Integer idx = 1;
    Boolean isReverse = isSome(diffArguments.adjoint_map);
    Operator mulEWOp = Operator.fromClassification(
      (NFOperator.MathClassification.MULTIPLICATION, NFOperator.SizeClassification.ELEMENT_WISE),
      operator.ty);
  algorithm
    if isReverse then
      arg_products := Expression.productOfListExceptSelf(arguments, makeMulFromOperator(operator));
    else
      diff_lists := arrayCreate(listLength(arguments), {});
    end if;
    for arg in arguments loop
      if isReverse then
        current_grad := diffArguments.current_grad;

        // product of remaining factors (k <> i)
        restProd := listGet(arg_products, idx);

        // Build local upstream = current_grad .* restProd, but flatten if restProd is also a MULTARY product.
        restArgs := match restProd
          local
            Operator mOp;
            list<Expression> rA;
          case Expression.MULTARY(operator = mOp, arguments = rA)
            guard Operator.getMathClassification(mOp) == NFOperator.MathClassification.MULTIPLICATION
          then rA;
          else {restProd};
        end match;

        localUp := Expression.MULTARY(
          listAppend({current_grad}, restArgs),
          {},
          mulEWOp); // may need to adapt this aswell to scalar when scalar

        // If current argument is scalar but the rest-product is array-shaped,
        // sum-reduce the local upstream to a scalar before recursing.
        if Expression.isScalar(arg) and Expression.hasArrayType(restProd) then
          localUp := typeSumCall(localUp);
        end if;
        diffArguments.current_grad := localUp;
      end if;

      (diff_arg, diffArguments) := differentiateExpression(arg, diffArguments);

      if isReverse then
        diffArguments.current_grad := current_grad;
      else
        for i in 1:arrayLength(diff_lists) loop
          diff_lists[i] := if i == idx then diff_arg :: diff_lists[i] else arg :: diff_lists[i];
        end for;
      end if;
      idx := idx + 1;
    end for;
    if not isReverse then
      for i in arrayLength(diff_lists):-1:1 loop
        new_arguments := Expression.MULTARY(listReverse(diff_lists[i]), {}, operator) :: new_arguments;
      end for;
    end if;
  end differentiateMultaryMultiplicationArgs;

  function differentiateEquationAttributes
    "Differentiates the residual variable for diffType JACOBIAN, if it exists.
    The cref has to be saved in the diff_map for this to work.
    ToDo: needs to be adapted for torn/inner equations"
    input output EquationAttributes attr;
    input DifferentiationArguments diffArguments;
  algorithm
    attr := match (attr, diffArguments)
      local
        Pointer<Variable> residualVar, diffedResidualVar;
        UnorderedMap<ComponentRef,ComponentRef> diff_map;

      case (EquationAttributes.EQUATION_ATTRIBUTES(residualVar = SOME(residualVar)),
         DIFFERENTIATION_ARGUMENTS(diff_map = SOME(diff_map), diffType = DifferentiationType.JACOBIAN))
        guard(UnorderedMap.contains(BVariable.getVarName(residualVar), diff_map))
        algorithm
          diffedResidualVar := BVariable.getVarPointer(UnorderedMap.getOrFail(BVariable.getVarName(residualVar), diff_map), sourceInfo());
          attr.residualVar := SOME(diffedResidualVar);
      then attr;

      else attr;

    end match;
  end differentiateEquationAttributes;

  function differentiateBinding
    input output Binding binding;
    input output DifferentiationArguments diffArgs;
  protected
    Option<Expression> opt_exp;
    Expression exp;
  algorithm
    opt_exp := Binding.getExpOpt(binding);
    if isSome(opt_exp) then
      (exp, diffArgs) := differentiateExpression(Util.getOption(opt_exp), diffArgs);
      binding := Binding.setExp(exp, binding);
    end if;
  end differentiateBinding;

  function sizeClassificationFromType
    input Type ty;
    output Operator.SizeClassification sc;
  algorithm
    sc := match Type.dimensionCount(ty)
      case 0 then NFOperator.SizeClassification.SCALAR;
      case 1 then NFOperator.SizeClassification.ELEMENT_WISE;
      case 2 then NFOperator.SizeClassification.MATRIX;
      else NFOperator.SizeClassification.ELEMENT_WISE;
    end match;
  end sizeClassificationFromType;

protected
  function minusOne
    input output Expression exp;
    input Operator op;
  algorithm
    exp := match exp
      local
        Real r;
        Integer i;
      case Expression.REAL(value = r)         then Expression.REAL(r - 1.0);
      case Expression.INTEGER(value = i)      then Expression.INTEGER(i - 1);
      else Expression.MULTARY({exp}, {Expression.makeOne(op.ty)}, op);
    end match;
  end minusOne;

  function expLog
    input output Expression exp;
  algorithm
    exp := match exp
      local
        Real r;
        Integer i;
      case Expression.REAL(value = r)     then Expression.REAL(log(r));
      case Expression.INTEGER(value = i)  then Expression.REAL(log(i));
      else Expression.CALL(Call.makeTypedCall(
        fn          = NFBuiltinFuncs.LOG_REAL,
        args        = {exp},
        variability = Expression.variability(exp),
        purity      = NFPrefixes.Purity.PURE
      ));
    end match;
  end expLog;

  function makeMulFromOperator
    input Operator operator;
    output Operator mulOp;
  algorithm
    mulOp := Operator.fromClassification((NFOperator.MathClassification.MULTIPLICATION, Operator.getSizeClassification(operator)), operator.ty);
  end makeMulFromOperator;

  function makePowerMul
    "The multiplication of the factors of the derivative of a power. For arrays
     they are multiplied element-wise, e.g. (x .^ r)' = r * x .^ (r - 1) .* x'."
    input Operator operator;
    output Operator mulOp;
  protected
    NFOperator.SizeClassification sc = Operator.getSizeClassification(operator);
  algorithm
    if sc == NFOperator.SizeClassification.ARRAY_SCALAR or sc == NFOperator.SizeClassification.SCALAR_ARRAY then
      sc := NFOperator.SizeClassification.ELEMENT_WISE;
    end if;
    mulOp := Operator.fromClassification((NFOperator.MathClassification.MULTIPLICATION, sc), operator.ty);
  end makePowerMul;

  function typeTransposeCall
    "Create a typed builtin transpose(mat) call without expanding mat.
     Returns mat if it is not an array with at least 2 dimensions."
    input Expression mat;
    output Expression tr;
  protected
    Type inTy = Expression.typeOf(mat);
    list<Type.Dimension> dims;
    Type elTy;
    Type resTy;
    NFCall call;
    NFPrefixes.Variability var = Expression.variability(mat);
    NFPrefixes.Purity pur = Expression.purity(mat);
  algorithm
    // Only handle array types
    if not Type.isArray(inTy) then
      tr := mat;
      return;
    end if;

    elTy := Type.arrayElementType(inTy);
    dims := Type.arrayDims(inTy);

    // Need at least 2 dimensions to transpose
    if listLength(dims) < 2 then
      tr := mat;
      return;
    end if;

    // Swap first two dimensions; keep the rest
    resTy := Type.ARRAY(
      elTy,
      listAppend({listGet(dims,2), listGet(dims,1)}, listRest(listRest(dims)))
    );

    call := NFCall.makeTypedCall(NFBuiltinFuncs.TRANSPOSE, {mat}, var, pur, resTy);
    tr := Expression.CALL(call);
  end typeTransposeCall;

    // Helper: build a typed builtin promote(A, n) call that appends (n - ndims(A)) singleton dims.
  function typePromoteCall
    input Expression arr;   // A (scalar or array)
    input Integer n;        // desired rank
    output Expression promoted;
  protected
    Type inTy = Expression.typeOf(arr);
    Type elTy;
    list<Type.Dimension> inDims;
    Integer m, k;
    list<Type.Dimension> ones = {};
    list<Type.Dimension> resDims;
    Type resTy;
    NFCall call;
    NFPrefixes.Variability var = Expression.variability(arr);
    NFPrefixes.Purity pur = Expression.purity(arr);
  algorithm
    elTy := if Type.isArray(inTy) then Type.arrayElementType(inTy) else inTy;
    inDims := if Type.isArray(inTy) then Type.arrayDims(inTy) else {};
    m := listLength(inDims);

    // Append singleton dims to the right until rank n
    for k in 1:max(0, n - m) loop
      ones := Dimension.fromInteger(1) :: ones;
    end for;
    resDims := List.append_reverse(ones, inDims);
    resTy := if n > 0 then Type.ARRAY(elTy, resDims) else elTy;

    call := NFCall.makeTypedCall(NFBuiltinFuncs.PROMOTE, {arr, Expression.INTEGER(n)}, var, pur, resTy);
    promoted := Expression.CALL(call);
  end typePromoteCall;


  function typeSumCall
    "
    Create a typed builtin sum(A) call without expanding A.
      Semantics:
        - If A is not an array => return A (defensive fallback).
        - If A is an array => return sum over all elements, resulting in a scalar of element type.
    "
    input Expression arr;
    output Expression s;
  protected
    Type inTy = Expression.typeOf(arr);
    list<Type.Dimension> dims;
    Type elTy;
    Type resTy;
    NFCall call;
    NFPrefixes.Variability var = Expression.variability(arr);
    NFPrefixes.Purity pur = Expression.purity(arr);
  algorithm
    // Not an array: just return expression (sum(x) == x)
    if not Type.isArray(inTy) then
      s := arr;
      return;
    end if;

    elTy := Type.arrayElementType(inTy);
    dims := Type.arrayDims(inTy);
    resTy := elTy; // always reduce to scalar of element type

    call := NFCall.makeTypedCall(NFBuiltinFuncs.SUM, {arr}, var, pur, resTy);
    s := Expression.CALL(call);
  end typeSumCall;

  // Drop the last array dimension by indexing it with 1:
  // arr[..., 1]. If arr is not an array, return it unchanged.
  function dropLastDimIndex1
    input Expression arr;
    output Expression res;
  protected
    Type ty = Expression.typeOf(arr);
    list<Type.Dimension> dims;
    Integer m, i;
    list<Subscript> subs = {};
  algorithm
    if not Type.isArray(ty) then
      res := arr; return;
    end if;

    dims := Type.arrayDims(ty);
    m := listLength(dims);
    if m <= 0 then
      res := arr; return;
    end if;

    // Build subscripts: WHOLE for first m-1 dims, INDEX(1) for last
    for i in 1:(m-1) loop
      subs := Subscript.WHOLE() :: subs;
    end for;
    subs := Subscript.INDEX(Expression.INTEGER(1)) :: subs;
    subs := listReverse(subs);

    res := Expression.applySubscripts(subs, arr, true);
  end dropLastDimIndex1;

  // Build vector[n] with elements A[i,i], i=1..n (literal array).
  function extractDiagonalVector
    input Expression A;     // matrix
    input Integer n;
    input Type vecTy;       // vector[n] type
    output Expression v;
  protected
    list<Expression> elems = {};
    Integer i;
  algorithm
    for i in 1:n loop
      elems := Expression.applySubscripts(
        { Subscript.INDEX(Expression.INTEGER(i)), Subscript.INDEX(Expression.INTEGER(i)) },
        A, true) :: elems;
    end for;
    v := Expression.ARRAY(vecTy, listArray(listReverse(elems)), false);
  end extractDiagonalVector;

  function dbg
    input String s;
  algorithm
    if Flags.isSet(Flags.DEBUG_ADJOINT) then
      print(s + "\n");
    end if;
  end dbg;

  function isUnloweredIterator
    "true for iterators that have no backend variable, e.g. of array constructors"
    input ComponentRef cref;
    output Boolean b = ComponentRef.isIterator(cref) and not InstNode.isVar(ComponentRef.node(cref));
  end isUnloweredIterator;

  function expressionHasIteratorCref
    input Expression exp;
    output Boolean hasIter;

    function foldIter
      input Expression e;
      input output Boolean b;
    algorithm
      b := match e
        case Expression.CREF() then b or ComponentRef.isIterator(e.cref);
        else b;
      end match;
    end foldIter;
  algorithm
    hasIter := Expression.fold(exp, foldIter, false);
  end expressionHasIteratorCref;

  function subscriptHasIterator
    input Subscript sub;
    output Boolean hasIter;
  algorithm
    hasIter := match sub
      case Subscript.INDEX() then expressionHasIteratorCref(sub.index);
      case Subscript.SLICE() then expressionHasIteratorCref(sub.slice);
      else false;
    end match;
  end subscriptHasIterator;

  function subscriptsHaveIterator
    input list<Subscript> subs;
    output Boolean hasIter = false;
  algorithm
    for sub in subs loop
      if subscriptHasIterator(sub) then
        hasIter := true;
        break;
      end if;
    end for;
  end subscriptsHaveIterator;

  function updateAdjointList
    input Option<list<Expression>> oldOpt;
    input Expression current_grad;
    output list<Expression> newList;
  protected
    list<Expression> oldList;
  algorithm
    newList := match oldOpt
      // probably the only case since empty list is used to initialize
      case SOME(oldList) then (current_grad :: oldList);
      else {current_grad};
    end match;
  end updateAdjointList;

  annotation(__OpenModelica_Interface="nbackend");
end NBDifferentiate;

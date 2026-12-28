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

encapsulated uniontype NFVerifyModel
  import FlatModel = NFFlatModel;

protected
  import List;
  import Error;
  import ErrorTypes;
  import DAE;
  import ElementSource;
  import ExecStat.execStat;
  import ComponentRef = NFComponentRef;
  import Equation = NFEquation;
  import Expression = NFExpression;
  import ExpandExp = NFExpandExp;
  import NFInstNode.InstNode;
  import Record = NFRecord;
  import SimplifyExp = NFSimplifyExp;
  import Variable = NFVariable;
  import Algorithm = NFAlgorithm;
  import Statement = NFStatement;
  import Binding = NFBinding;
  import Subscript = NFSubscript;
  import Dimension = NFDimension;
  import Util;
  import Type = NFType;
  import NFPrefixes.Variability;
  import Operator = NFOperator;

public
  function verify
    input FlatModel flatModel;
    input Boolean isPartial;
  algorithm
    for var in flatModel.variables loop
      verifyVariable(var, isPartial);
    end for;

    for eq in flatModel.equations loop
      verifyEquation(eq, isPartial);
    end for;

    for ieq in flatModel.initialEquations loop
      verifyEquation(ieq, isPartial);
    end for;

    for alg in flatModel.algorithms loop
      verifyAlgorithm(alg, isPartial);
    end for;

    for ialg in flatModel.initialAlgorithms loop
      verifyAlgorithm(ialg, isPartial);
    end for;

    // check for discrete real variables not assigned in when equations (#5836)
    if not isPartial then
      checkDiscreteReal(flatModel);
    end if;

    execStat(getInstanceName());
  end verify;

protected
  function verifyVariable
    input Variable var;
    input Boolean isPartial;
  algorithm
    verifyBinding(var.binding, isPartial);

    for attr in var.typeAttributes loop
      verifyBinding(Util.tuple22(attr), isPartial);
    end for;

    for v in var.children loop
      verifyVariable(v, isPartial);
    end for;
  end verifyVariable;

  function verifyBinding
    input Binding binding;
    input Boolean isPartial;
  algorithm
    if Binding.isBound(binding) then
      verifyExp(Binding.getTypedExp(binding), isPartial, Binding.getInfo(binding));
    end if;
  end verifyBinding;

  function verifyEquation
    input Equation eq;
    input Boolean isPartial;
  algorithm
    () := match eq
      case Equation.WHEN()
        guard not isPartial
        algorithm
          verifyWhenEquation(eq.branches, eq.source);
        then
          ();

      case Equation.FOR()
        algorithm
          verifyForEquation(eq, isPartial);
        then
          ();

      else ();
    end match;

    Equation.applyExpShallow(eq, function verifyExp(isPartial = isPartial, info = Equation.info(eq)));
  end verifyEquation;

  function verifyWhenEquation
    "Checks that each branch in a when-equation has the same set of crefs on the lhs."
    input list<Equation.Branch> branches;
    input DAE.ElementSource source;
  protected
    list<ComponentRef> crefs1, crefs2;
    list<Equation.Branch> rest_branches;
    list<Equation> body;
  algorithm
    Equation.Branch.BRANCH(body = body) :: rest_branches := branches;
    crefs1 := whenEquationBranchCrefs(body);

    for branch in rest_branches loop
      Equation.Branch.BRANCH(body = body) := branch;
      crefs2 := whenEquationBranchCrefs(body);

      checkCrefSetEquality(crefs1, crefs2, Error.DIFFERENT_VARIABLES_SOLVED_IN_ELSEWHEN, source);
    end for;
  end verifyWhenEquation;

  function whenEquationBranchCrefs
    "Helper function to verifyWhenEquation, returns the set of crefs that the
     given list of equations contains on the lhs."
    input list<Equation> eql;
    output list<ComponentRef> crefs = {};
  algorithm
    for eq in eql loop
      crefs := match eq
        case Equation.EQUALITY()       then whenEquationEqualityCrefs(eq.lhs, crefs);
        case Equation.IF()             then whenEquationIfCrefs(eq.branches, eq.source, crefs);
        else crefs;
      end match;
    end for;

    crefs := List.sort(crefs, ComponentRef.isGreater);
    crefs := List.sortedUnique(crefs, ComponentRef.isEqual);
  end whenEquationBranchCrefs;

  function whenEquationEqualityCrefs
    input Expression lhsExp;
    input output list<ComponentRef> crefs;
  algorithm
    crefs := match lhsExp
      case Expression.CREF()
        then if ComponentRef.isWild(lhsExp.cref) then crefs else lhsExp.cref :: crefs;
      case Expression.TUPLE()
        then List.fold(lhsExp.elements, whenEquationEqualityCrefs, crefs);
      else crefs;
    end match;
  end whenEquationEqualityCrefs;

  function whenEquationIfCrefs
    "Checks that the left-hand sides of the given if-equation branches consists
     of the same set of crefs, and adds that set to the given set of crefs."
    input list<Equation.Branch> branches;
    input DAE.ElementSource source;
    input output list<ComponentRef> crefs;
  protected
    list<ComponentRef> crefs1, crefs2;
    list<Equation.Branch> rest_branches;
    list<Equation> body;
    Expression condition;
  algorithm
    Equation.Branch.BRANCH(body = body) :: rest_branches := branches;
    crefs1 := whenEquationBranchCrefs(body);

    // the else branch has the condition true, it may only be left out for parameter conditions
    Equation.Branch.BRANCH(condition = condition) := List.last(branches);
    if not listEmpty(crefs1) and not Expression.isTrue(condition) and
       List.any(branches, isNonParameterBranch) then
      Error.addSourceMessage(Error.IF_EQUATION_MISSING_ELSE, {}, ElementSource.getInfo(source));
      fail();
    end if;

    for branch in rest_branches loop
      Equation.Branch.BRANCH(body = body) := branch;
      crefs2 := whenEquationBranchCrefs(body);

      // All the branches must have the same set of crefs on the lhs.
      checkCrefSetEquality(crefs1, crefs2, Error.WHEN_IF_VARIABLE_MISMATCH, source);
    end for;

    crefs := listAppend(crefs1, crefs);
  end whenEquationIfCrefs;

  function isNonParameterBranch
    input Equation.Branch branch;
    output Boolean res;
  algorithm
    res := match branch
      case Equation.Branch.BRANCH() then branch.conditionVar > Variability.PARAMETER;
      else true;
    end match;
  end isNonParameterBranch;

  function checkCrefSetEquality
    input list<ComponentRef> crefs1;
    input list<ComponentRef> crefs2;
    input ErrorTypes.Message errMsg;
    input DAE.ElementSource source;
  algorithm
    // Assume the user isn't mixing different ways of subscripting array
    // varibles in the different branches, and just check the sets as is.
    if List.isEqualOnTrue(crefs1, crefs2, ComponentRef.isEqual) then
      return;
    end if;

    // If the sets didn't match, expand arrays into scalars and try again.
    if List.isEqualOnTrue(expandCrefSet(crefs1), expandCrefSet(crefs2), ComponentRef.isEqual) then
      return;
    end if;

    // Couldn't get the sets to match, print an error and fail.
    Error.addSourceMessage(errMsg, {}, ElementSource.getInfo(source));
    fail();
  end checkCrefSetEquality;

  function expandCrefSet
    input list<ComponentRef> crefs;
    output list<ComponentRef> outCrefs = {};
  protected
    Expression exp;
    array<Expression> expl;
  algorithm
    for cref in crefs loop
      exp := Expression.fromCref(cref);
      exp := ExpandExp.expandCref(exp);

      if Expression.isArray(exp) then
        expl := Expression.arrayElements(exp);
        outCrefs := listAppend(list(Expression.toCref(e) for e in expl), outCrefs);
      else
        outCrefs := cref :: outCrefs;
      end if;
    end for;

    outCrefs := List.sort(outCrefs, ComponentRef.isGreater);
    outCrefs := List.sortedUnique(outCrefs, ComponentRef.isEqual);
  end expandCrefSet;

  function verifyForEquation
    "Checks the subscripts in a for-equation that is not unrolled, for the first
     and the last value of the iterator."
    input Equation eq;
    input Boolean isPartial;
  protected
    InstNode iterator;
    Option<Expression> range;
    list<Equation> body;
  algorithm
    Equation.FOR(iterator = iterator, range = range, body = body) := eq;

    if isSome(range) then
      for value in rangeLimits(SimplifyExp.simplify(Util.getOption(range))) loop
        for body_eq in Equation.replaceIteratorList(body, iterator, value) loop
          verifyIteration(body_eq, isPartial);
        end for;
      end for;
    end if;
  end verifyForEquation;

  function rangeLimits
    input Expression range;
    output list<Expression> limits;
  algorithm
    limits := match range
      local
        Integer start, step, stop;

      case Expression.RANGE(start = Expression.INTEGER(start), step = NONE(), stop = Expression.INTEGER(stop))
        then if start > stop then {} else {Expression.INTEGER(start), Expression.INTEGER(stop)};

      case Expression.RANGE(start = Expression.INTEGER(start), step = SOME(Expression.INTEGER(step)), stop = Expression.INTEGER(stop))
        then if step == 0 or (stop - start) * step < 0 then {} else
          {Expression.INTEGER(start), Expression.INTEGER(start + intDiv(stop - start, step) * step)};

      else {};
    end match;
  end rangeLimits;

  function verifyIteration
    input Equation eq;
    input Boolean isPartial;
  algorithm
    () := match eq
      case Equation.FOR()  algorithm verifyForEquation(eq, isPartial); then ();
      case Equation.IF()   algorithm verifyIterationBranches(eq.branches, isPartial); then ();
      case Equation.WHEN() algorithm verifyIterationBranches(eq.branches, isPartial); then ();
      else
        algorithm
          Equation.applyExp(eq, function verifyIterationExp(isPartial = isPartial, info = Equation.info(eq)));
        then
          ();
    end match;
  end verifyIteration;

  function verifyIterationBranches
    input list<Equation.Branch> branches;
    input Boolean isPartial;
  algorithm
    () := match branches
      local
        Expression condition;
        list<Equation> body;
        list<Equation.Branch> rest;

      case Equation.Branch.BRANCH(condition = condition, body = body) :: rest
        algorithm
          condition := SimplifyExp.simplify(condition);

          if not Expression.isFalse(condition) then
            for eq in body loop
              verifyIteration(eq, isPartial);
            end for;
          end if;

          if not Expression.isTrue(condition) then
            verifyIterationBranches(rest, isPartial);
          end if;
        then
          ();

      else ();
    end match;
  end verifyIterationBranches;

  function verifyIterationExp
    input Expression exp;
    input Boolean isPartial;
    input SourceInfo info;
  algorithm
    // Simplify the expression to remove the branches that are not used in this iteration.
    verifyExp(SimplifyExp.simplify(exp), isPartial, info);
  end verifyIterationExp;

  function verifyAlgorithm
    input Algorithm alg;
    input Boolean isPartial;
  algorithm
    Algorithm.apply(alg, function verifyStatement(isPartial = isPartial));
  end verifyAlgorithm;

  function verifyStatement
    input Statement stmt;
    input Boolean isPartial;
  algorithm
    Statement.applyExp(stmt, function verifyExp(isPartial = isPartial, info = Statement.info(stmt)));
  end verifyStatement;

  function verifyExp
    input Expression exp;
    input Boolean isPartial;
    input SourceInfo info;
  algorithm
    Expression.apply(exp, function verifyExp_traverser(isPartial = isPartial, info = info));
  end verifyExp;

  function verifyExp_traverser
    input Expression exp;
    input Boolean isPartial;
    input SourceInfo info;
  algorithm
    () := match exp
      case Expression.CREF()
        algorithm
          checkSubscriptBoundsCref(exp.cref, isPartial, info);
        then
          ();

      case Expression.BINARY(operator = Operator.OPERATOR(op = NFOperator.Op.POW, integerRHS = false))
        guard Expression.isNegative(exp.exp1) and Expression.isReal(exp.exp2)
        algorithm
          Error.addSourceMessage(Error.INVALID_NEGATIVE_POW,
            {Expression.toString(exp.exp1), Expression.toString(exp.exp2)}, info);

          if not isPartial then
            fail();
          end if;
        then
          ();
      else ();
    end match;
  end verifyExp_traverser;

  function checkSubscriptBoundsCref
    input ComponentRef cref;
    input Boolean isPartial;
    input SourceInfo info;
  algorithm
    () := match cref
      local
        list<Dimension> dims;
        list<Subscript> subs;
        Dimension d;
        Integer int_sub, index;

      case ComponentRef.CREF(subscripts = subs as _ :: _, ty = Type.ARRAY(dimensions = dims))
        algorithm
          index := 1;

          for s in subs loop
            d :: dims := dims;

            if Subscript.isScalarLiteral(s) and Dimension.isKnown(d) then
              int_sub := Subscript.toInteger(s);

              if int_sub < 1 or int_sub > Dimension.size(d) then
                Error.addSourceMessage(Error.ARRAY_INDEX_OUT_OF_BOUNDS,
                  {Subscript.toString(s), String(index),
                   Dimension.toString(d), ComponentRef.firstName(cref)}, info);

                if not isPartial then
                  fail();
                end if;
              end if;
            end if;

            index := index + 1;
          end for;

          checkSubscriptBoundsCref(cref.restCref, isPartial, info);
        then
          ();

      else ();
    end match;
  end checkSubscriptBoundsCref;

  function checkDiscreteReal
    "author: kabdelhak 2020-06
    Checks if all discrete real variables are defined by a when-statement.
    Linear with respect to the number of equations and variables. It traverses
    each equation and collects all relevant component references and afterwards
    checks if any discrete real variables were not defined by a when-statement.
    Ticket: #5836"
    input FlatModel flatModel;
  protected
    UnorderedSet<ComponentRef> discrete_reals;
    list<Variable> illegal_discrete_vars = {};
  algorithm
    // use hash and equality that ignores subscripts to handle arrays
    discrete_reals := UnorderedSet.new(ComponentRef.hashStrip, ComponentRef.isEqualStrip);

    // collect all lhs crefs that are discrete and real from equations
    for eqn in flatModel.equations loop
      checkDiscreteRealEquation(eqn, discrete_reals, false);
    end for;

    // collect all lhs crefs that are discrete and real from algorithms
    for alg in flatModel.algorithms loop
      for statement in alg.statements loop
        checkDiscreteRealStatement(statement, discrete_reals, false);
      end for;
    end for;

    // check if all discrete real variables are assigned in when bodys
    for variable in flatModel.variables loop
      // check variability and not type for discrete variables
      if Variable.variability(variable) == Variability.DISCRETE and Type.isReal(Type.arrayElementType(variable.ty)) and
         not UnorderedSet.contains(variable.name, discrete_reals) then
        illegal_discrete_vars := variable :: illegal_discrete_vars;
      end if;
    end for;

    // report error if there are any
    if not listEmpty(illegal_discrete_vars) then
      for var in illegal_discrete_vars loop
        Error.addSourceMessage(Error.DISCRETE_REAL_UNDEFINED,
          {ComponentRef.toString(ComponentRef.stripSubscriptsAll(var.name))}, var.info);
      end for;
      fail();
    end if;
  end checkDiscreteReal;

protected
  function checkDiscreteRealBranch
    "author: kabdelhak 2020-06
    collects all single discrete real crefs on the LHS of the body eqns of a
    when (or nested if inside when) branch."
    input Equation.Branch branch;
    input output UnorderedSet<ComponentRef> discreteReals;
    input Boolean when_found;
  algorithm
    () := match branch
      case Equation.BRANCH() guard(when_found)
        algorithm
          for eqn in branch.body loop
            checkDiscreteRealEquation(eqn, discreteReals, when_found);
          end for;
        then
          ();

      else ();
    end match;
  end checkDiscreteRealBranch;

  function checkDiscreteRealEquation
    "author: kabdelhak 2020-06
    collects all single discrete real crefs on the LHS of a branch which is
    part of a when eqn body. Only use to analyze when equation bodys!"
    input Equation body_eqn;
    input UnorderedSet<ComponentRef> discreteReals;
    input Boolean when_found;
  algorithm
    () := match body_eqn
      local
        Expression lhs;
        list<Equation> body;
        list<Equation.Branch> branches;

      case Equation.EQUALITY(lhs = lhs)
        guard(when_found)
        algorithm
          checkDiscreteRealExp(lhs, discreteReals);
        then
          ();

      // traverse nested if equations. It suffices if the variable is defined in ANY branch.
      case Equation.IF(branches = branches)
        algorithm
          for branch in branches loop
            checkDiscreteRealBranch(branch, discreteReals, when_found);
          end for;
        then
          ();

      // traverse when body
      case Equation.WHEN(branches = branches)
        algorithm
          for branch in branches loop
            checkDiscreteRealBranch(branch, discreteReals, true);
          end for;
        then
          ();

      // what if LHS is indexed? :(
      case Equation.FOR(body = body)
        algorithm
          for eqn in body loop
            checkDiscreteRealEquation(eqn, discreteReals, when_found);
          end for;
        then
          ();

      else ();
    end match;
  end checkDiscreteRealEquation;

  function checkDiscreteRealStatement
    "author: kabdelhak 2020-06
    collects all single discrete real crefs on the LHS of a statement which is
    part of a when algorithm body."
    input Statement statement;
    input UnorderedSet<ComponentRef> discreteReals;
    input Boolean when_found;
  algorithm
    () := match statement
      local
        Expression lhs;
        list<tuple<Expression, list<Statement>>> branches;
        list<Statement> body;

      case Statement.WHEN(branches = branches)
        algorithm
          for branch in branches loop
            (_, body) := branch;
            for statement in body loop
              checkDiscreteRealStatement(statement, discreteReals, true);
            end for;
          end for;
        then
          ();

      case Statement.ASSIGNMENT(lhs = lhs) guard(when_found)
        algorithm
          checkDiscreteRealExp(lhs, discreteReals);
        then
          ();

      // traverse nested if Algorithms. It suffices if the variable is defined in ANY branch.
      case Statement.IF(branches = branches)
        algorithm
          for branch in branches loop
            (_, body) := branch;
            for stmt in body loop
              checkDiscreteRealStatement(stmt, discreteReals, when_found);
            end for;
          end for;
        then
          ();

      // what if the LHS is indexed? :(
      case Statement.FOR(body = body)
        algorithm
          for statement in body loop
            checkDiscreteRealStatement(statement, discreteReals, when_found);
          end for;
        then
          ();

      else ();
    end match;
  end checkDiscreteRealStatement;

  function checkDiscreteRealExp
    "author: kabdelhak 2020-06
    collects all single discrete real crefs of an expression which represents the LHS."
    input Expression exp;
    input UnorderedSet<ComponentRef> discreteReals;
  algorithm
    () := match exp
      local
         Type ty;
         ComponentRef cref;
         list<Expression> elements;
         InstNode cls;

      // only add if it is a real variable, we cannot check for discrete here
      // since only the variable has variablity information
      // Type.isDiscrete does always return false for REAL
      case Expression.CREF(ty = ty, cref = cref)
        guard(Type.isReal(Type.arrayElementType(ty)))
        algorithm
          UnorderedSet.add(cref, discreteReals);
        then
          ();

      case Expression.CREF(ty = ty as Type.COMPLEX(), cref = cref)
        guard(Type.isRecord(ty))
        algorithm
          checkDiscreteRealRecord(cref, Type.complexNode(ty), discreteReals);
        then
          ();

      case Expression.TUPLE(elements = elements)
        algorithm
          for element in elements loop
            checkDiscreteRealExp(element, discreteReals);
          end for;
        then
          ();

      else ();
    end match;
  end checkDiscreteRealExp;

  function checkDiscreteRealRecord
    input ComponentRef cref;
    input InstNode cls;
    input UnorderedSet<ComponentRef> discreteReals;
  protected
    ComponentRef element;
    list<InstNode> inputs;
    Type ty;
  algorithm
    UnorderedSet.add(cref, discreteReals);
    // also add all record elements
    (inputs, _, _) := Record.collectRecordParams(cls);
    for node in inputs loop
      ty := InstNode.getType(node);
      element := ComponentRef.prefixCref(node, ty, {}, cref);
      UnorderedSet.add(element, discreteReals);
      ty := Type.arrayElementType(ty);
      if Type.isRecord(ty) then
        checkDiscreteRealRecord(element, Type.complexNode(ty), discreteReals);
      end if;
    end for;
  end checkDiscreteRealRecord;

  annotation(__OpenModelica_Interface="nf_frontend");
end NFVerifyModel;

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

encapsulated uniontype NSimGenericCall
"file:        NSimGenericCall.mo
 package:     NSimGenericCall
 description: This file contains the data types and functions for generic for loop calls.
"
public
  // self import
  import SimGenericCall = NSimGenericCall;

protected
  // NB import
  import NBEquation.{Equation, EquationPointer, Iterator, IfEquationBody, WhenEquationBody, WhenStatement};

  // NF import
  import ComponentRef = NFComponentRef;
  import ConvertDAE = NFConvertDAE;
  import DAE;
  import DAEUtil;
  import OldComponentReference = ComponentReference;
  import OldExpression = Expression;
  import Expression = NFExpression;
  import ExpressionSimplify;
  import Operator = NFOperator;
  import SimplifyExp = NFSimplifyExp;
  import Statement = NFStatement;
  import Type = NFType;

  // old backend import
  import OldSimCode = SimCode;
  import OldBackendDAE = BackendDAE;

  import NSimCode.Identifier;

public
  record SINGLE_GENERIC_CALL
    Integer index;
    list<SimIterator> iters;
    Expression lhs;
    Expression rhs;
    Boolean resizable;
  end SINGLE_GENERIC_CALL;

  record IF_GENERIC_CALL
    Integer index;
    list<SimIterator> iters;
    list<SimBranch> branches;
    Boolean resizable;
  end IF_GENERIC_CALL;

  record WHEN_GENERIC_CALL
    Integer index;
    list<SimIterator> iters;
    list<SimBranch> branches;
    Boolean resizable;
  end WHEN_GENERIC_CALL;

  function mapShallow
    input output SimGenericCall call;
    input mapExp func;
    partial function mapExp
      input output Expression exp;
    end mapExp;
  algorithm
    call := match call
      case SINGLE_GENERIC_CALL() algorithm
        call.lhs := func(call.lhs);
        call.rhs := func(call.rhs);
      then call;
      case IF_GENERIC_CALL() algorithm
        call.branches := list(SimBranch.mapShallow(branch, func) for branch in call.branches);
      then call;
      case WHEN_GENERIC_CALL() algorithm
        call.branches := list(SimBranch.mapShallow(branch, func) for branch in call.branches);
      then call;
      else call;
    end match;
  end mapShallow;

  function getIterators
    input SimGenericCall call;
    output list<SimIterator> iters;
  algorithm
    iters := match call
      case SINGLE_GENERIC_CALL() then call.iters;
      case IF_GENERIC_CALL() then call.iters;
      case WHEN_GENERIC_CALL() then call.iters;
      else {};
    end match;
  end getIterators;

  function toString
    input SimGenericCall call;
    output String str;
  algorithm
    str := match call
      case SINGLE_GENERIC_CALL() then "(" + intString(call.index) + ") [SNGL]: "
        + List.toString(call.iters, SimIterator.toString) + "\n\t"
        + Expression.toString(call.lhs) + " = " + Expression.toString(call.rhs);
      case IF_GENERIC_CALL() then "(" + intString(call.index) + ") [-IF-]: "
        + List.toString(call.iters, SimIterator.toString) + "\n\t"
        + List.toStringCustom(call.branches, SimBranch.toString, "", "", "\telse", "");
      case WHEN_GENERIC_CALL() then "(" + intString(call.index) + ") [WHEN]: "
        + List.toString(call.iters, SimIterator.toString) + "\n\t"
        + List.toStringCustom(call.branches, SimBranch.toString, "", "", "\telse", "");
      else "CALL_NOT_SUPPORTED";
    end match;
  end toString;

  function fromIdentifier
    input tuple<Identifier, Integer> ident_tpl;
    output SimGenericCall call;
  protected
    Pointer<Equation> eqn_ptr;
    Integer index;
    Boolean resizable;
    Equation body, eqn;
  algorithm
    (Identifier.IDENTIFIER(eqn = eqn_ptr, resizable = resizable), index) := ident_tpl;
    eqn := Pointer.access(eqn_ptr);
    call := match eqn
      local
        list<SimIterator> iters;

      case Equation.FOR_EQUATION(body = {body as Equation.IF_EQUATION()}) algorithm
        iters := SimIterator.fromIterator(eqn.iter);
      then IF_GENERIC_CALL(
          index     = index,
          iters     = iters,
          branches  = SimBranch.fromIfBody(body.body),
          resizable = resizable);

      case Equation.FOR_EQUATION(body = {body as Equation.WHEN_EQUATION()}) algorithm
        iters := SimIterator.fromIterator(eqn.iter);
      then WHEN_GENERIC_CALL(
          index     = index,
          iters     = iters,
          branches  = SimBranch.fromWhenBody(body.body),
          resizable = resizable);

      case Equation.FOR_EQUATION(body = {body}) algorithm
        iters := SimIterator.fromIterator(eqn.iter);
      then SINGLE_GENERIC_CALL(
          index     = index,
          iters     = iters,
          lhs       = Util.getOption(Equation.getLHS(body)),
          rhs       = Util.getOption(Equation.getRHS(body)),
          resizable = resizable);

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for incorrect equation: " + Equation.toString(eqn)});
      then fail();
    end match;
  end fromIdentifier;

  function convert
    input SimGenericCall call;
    output OldSimCode.SimGenericCall old_call;
  algorithm
    old_call := match call
      case SINGLE_GENERIC_CALL() then OldSimCode.SINGLE_GENERIC_CALL(
        index     = call.index,
        iters     = list(SimIterator.convert(iter) for iter in call.iters),
        lhs       = Expression.toDAE(call.lhs),
        rhs       = setRelationAsub(Expression.toDAE(call.rhs), relationAsub(call.iters)),
        resizable = call.resizable);
      case IF_GENERIC_CALL() then OldSimCode.IF_GENERIC_CALL(
        index     = call.index,
        iters     = list(SimIterator.convert(iter) for iter in call.iters),
        branches  = list(SimBranch.convert(branch) for branch in call.branches),
        resizable = call.resizable);
      case WHEN_GENERIC_CALL() then OldSimCode.WHEN_GENERIC_CALL(
        index     = call.index,
        iters     = list(SimIterator.convert(iter) for iter in call.iters),
        branches  = list(SimBranch.convert(branch) for branch in call.branches),
        resizable = call.resizable);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for incorrect call: " + toString(call)});
      then fail();
     end match;
  end convert;

  function relationAsub
    "The relations of an event condition in a loop have one storedRelations[] slot per
    iteration. The first iterator is the fastest, see SimIterator.flatIndex and
    DAE.RELATION.optionExpisASUB."
    input list<SimIterator> iters;
    output Option<tuple<DAE.Exp, Integer, Integer>> asub = NONE();
  protected
    DAE.Exp name;
  algorithm
    for iter in listReverse(iters) loop
      asub := match iter
        case SimIterator.SIM_ITERATOR_RANGE() algorithm
          name := DAE.CREF(ComponentRef.toDAE(iter.name), DAE.T_INTEGER_DEFAULT);
        then addIterations(asub, name, Expression.toDAE(iter.start), Expression.toDAE(iter.step), Expression.toDAE(iter.size));
        case SimIterator.SIM_ITERATOR_LIST() algorithm
          name := DAE.CREF(ComponentRef.toDAE(iter.name), DAE.T_INTEGER_DEFAULT);
        then addListIterations(asub, name, list(DAE.ICONST(i) for i in iter.lst));
      end match;
    end for;
  end relationAsub;

  function addIterations
    "adds a loop inside of the loops of asub"
    input output Option<tuple<DAE.Exp, Integer, Integer>> asub;
    input DAE.Exp iter;
    input DAE.Exp start;
    input DAE.Exp step;
    input DAE.Exp size;
  algorithm
    asub := match (asub, start, step)
      local
        DAE.Exp outerIter, index;
        Integer first, inc;
      case (NONE(), DAE.ICONST(first), DAE.ICONST(inc)) then SOME((iter, first, inc));
      case (NONE(), _, _) then SOME((iterationIndex(iter, start, step), 0, 1));
      case (SOME((outerIter, first, inc)), _, _) algorithm
        index := OldExpression.expMul(iterationIndex(outerIter, DAE.ICONST(first), DAE.ICONST(inc)), size);
        index := ExpressionSimplify.simplify(OldExpression.expAdd(index, iterationIndex(iter, start, step)));
      then SOME((index, 0, 1));
    end match;
  end addIterations;

  function addListIterations
    "adds a loop over a list of values inside of the loops of asub"
    input output Option<tuple<DAE.Exp, Integer, Integer>> asub;
    input DAE.Exp iter;
    input list<DAE.Exp> values;
  protected
    Integer n = listLength(values), i = n - 1;
    DAE.Exp index = DAE.ICONST(i);
  algorithm
    // if iter == values[1] then 0 else if iter == values[2] then 1 else ...
    for value in listReverse(values) loop
      if i < n - 1 then
        index := DAE.IFEXP(DAE.RELATION(iter, DAE.EQUAL(DAE.T_INTEGER_DEFAULT), value, -1, NONE()), DAE.ICONST(i), index);
      end if;
      i := i - 1;
    end for;
    asub := addIterations(asub, index, DAE.ICONST(0), DAE.ICONST(1), DAE.ICONST(n));
  end addListIterations;

  function iterationIndex
    "(iter - start)/step"
    input DAE.Exp iter;
    input DAE.Exp start;
    input DAE.Exp step;
    output DAE.Exp index = ExpressionSimplify.simplify(OldExpression.expSub(iter, start));
  algorithm
    index := match step
      case DAE.ICONST(1) then index;
      else OldExpression.makePureBuiltinCall("div", {index, step}, DAE.T_INTEGER_DEFAULT);
    end match;
  end iterationIndex;

  function setRelationAsub
    "sets the iteration offset of the relations with a storedRelations[] slot"
    input output DAE.Exp exp;
    input Option<tuple<DAE.Exp, Integer, Integer>> asub;
  algorithm
    if isSome(asub) then
      (exp, _) := OldExpression.traverseExpBottomUp(exp, setRelationAsubExp, asub);
    end if;
  end setRelationAsub;

  function setRelationAsubExp
    input output DAE.Exp exp;
    input output Option<tuple<DAE.Exp, Integer, Integer>> asub;
  algorithm
    exp := match exp
      case DAE.RELATION(optionExpisASUB = NONE()) guard(exp.index >= 0)
        then DAE.RELATION(exp.exp1, exp.operator, exp.exp2, exp.index, asub);
      else exp;
    end match;
  end setRelationAsubExp;

  function setRelationAsubStatements
    "sets the iteration offset of the relations in for-statements, see relationAsub"
    input output list<DAE.Statement> stmts;
    input Option<tuple<DAE.Exp, Integer, Integer>> asub = NONE();
  protected
    list<DAE.Statement> acc = {};
    Option<tuple<DAE.Exp, Integer, Integer>> for_asub;
  algorithm
    for stmt in stmts loop
      stmt := match stmt
        local
          DAE.Statement new_stmt;
          DAE.Exp iter;
        case new_stmt as DAE.STMT_FOR() algorithm
          iter := DAE.CREF(DAE.CREF_IDENT(new_stmt.iter, new_stmt.type_, {}), new_stmt.type_);
          for_asub := match new_stmt.range
            local
              DAE.Exp start, step, stop, size;
              Option<DAE.Exp> ostep;
              list<DAE.Exp> values;
            case DAE.RANGE(start = start, step = ostep, stop = stop) algorithm
              step := Util.getOptionOrDefault(ostep, DAE.ICONST(1));
              size := ExpressionSimplify.simplify(OldExpression.expAdd(iterationIndex(stop, start, step), DAE.ICONST(1)));
            then addIterations(asub, iter, start, step, size);
            case DAE.ARRAY(array = values) then addListIterations(asub, iter, values);
            else NONE();
          end match;
          new_stmt.statementLst := setRelationAsubStatements(new_stmt.statementLst, for_asub);
        then new_stmt;
        case new_stmt as DAE.STMT_IF() algorithm
          new_stmt.exp := setRelationAsub(new_stmt.exp, asub);
          new_stmt.statementLst := setRelationAsubStatements(new_stmt.statementLst, asub);
          new_stmt.else_ := setRelationAsubElse(new_stmt.else_, asub);
        then new_stmt;
        else algorithm
          if isSome(asub) then
            ({new_stmt}, _) := DAEUtil.traverseDAEStmts({stmt}, setRelationAsubStmtExp, asub);
          else
            new_stmt := stmt;
          end if;
        then new_stmt;
      end match;
      acc := stmt :: acc;
    end for;
    stmts := listReverse(acc);
  end setRelationAsubStatements;

  function setRelationAsubElse
    input output DAE.Else else_;
    input Option<tuple<DAE.Exp, Integer, Integer>> asub;
  algorithm
    else_ := match else_
      local
        DAE.Else new_else;
      case new_else as DAE.ELSEIF() algorithm
        new_else.exp := setRelationAsub(new_else.exp, asub);
        new_else.statementLst := setRelationAsubStatements(new_else.statementLst, asub);
        new_else.else_ := setRelationAsubElse(new_else.else_, asub);
      then new_else;
      case new_else as DAE.ELSE() algorithm
        new_else.statementLst := setRelationAsubStatements(new_else.statementLst, asub);
      then new_else;
      else else_;
    end match;
  end setRelationAsubElse;

  function setRelationAsubStmtExp
    input output DAE.Exp exp;
    input DAE.Statement stmt;
    input output Option<tuple<DAE.Exp, Integer, Integer>> asub;
  algorithm
    exp := setRelationAsub(exp, asub);
  end setRelationAsubStmtExp;

  uniontype SimIterator
    record SIM_ITERATOR_RANGE
      ComponentRef name;
      Expression start;
      Expression step;
      Expression stop;
      Expression size;
      list<DependentIterator> sub_iter;
    end SIM_ITERATOR_RANGE;

    record SIM_ITERATOR_LIST
      ComponentRef name;
      list<Integer> lst;
      Integer size;
      list<DependentIterator> sub_iter;
    end SIM_ITERATOR_LIST;

    function toString
      input SimIterator iter;
      output String str;
      function subIterString
        input list<DependentIterator> sub_iter;
        output String str = List.toStringCustom(list(Util.tuple21(tpl) for tpl in sub_iter), ComponentRef.toString, "", "(", ", ", ")", false);
      end subIterString;
    algorithm
      str := match iter
        case SIM_ITERATOR_RANGE() then "{" + ComponentRef.toString(iter.name) + " | start:" + Expression.toString(iter.start) + ", step:" + Expression.toString(iter.step) + ", stop:" + Expression.toString(iter.stop) + ", size: " + Expression.toString(iter.size) + "}" + subIterString(iter.sub_iter);
        case SIM_ITERATOR_LIST()  then "{" + ComponentRef.toString(iter.name) + " | list: " + List.toString(iter.lst, intString, List.Style.FLAT_CURLY_SHORT) + "}" + subIterString(iter.sub_iter);
      end match;
    end toString;

    function fromIterator
      "create sim iterator from backend iterator.
      Note: needs to reverse the order of iterators since it needs to be mapped inner first"
      input Iterator iter;
      output list<SimIterator> sim_iter = {};
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
      ComponentRef name;
      Operator addOp, mulOp;
      Expression range, step, size;
      Option<Iterator> map;
      list<Integer> lst;
      list<DependentIterator> sub_iter;
    algorithm
      (names, ranges, maps) := Iterator.getFrames(iter);
      for tpl in List.zip3(names, ranges, maps) loop
        (name, range, map) := tpl;
        sim_iter := match range
          case Expression.RANGE() algorithm
            step      := Util.getOptionOrDefault(range.step, Expression.INTEGER(1));
            addOp     := Operator.makeAddCheckType(Expression.typeOf(range.start));
            mulOp     := Operator.makeMulCheckType(Expression.typeOf(range.start));
            size      := match (range.start, step, range.stop)
              local
                Integer i1, i2, i3;
              case (Expression.INTEGER(i1), Expression.INTEGER(i2), Expression.INTEGER(i3)) guard(i2 <> 0)
              then Expression.INTEGER(intMax(intDiv(i3 - i1 + i2, i2), 0));
              else algorithm
                // build the size expression (stop-start)/step+1
                size    := Expression.MULTARY({range.stop}, {range.start}, addOp);
                size    := Expression.MULTARY({size}, {step}, mulOp);
                size    := Expression.MULTARY({size, Expression.INTEGER(1)}, {}, addOp);
              then SimplifyExp.simplify(size);
            end match;
            sub_iter  := if isSome(map) then subIterators(Util.getOption(map)) else {};
          then SIM_ITERATOR_RANGE(name, range.start, step, range.stop, size, sub_iter) :: sim_iter;

          case Expression.ARRAY() guard(range.literal) algorithm
            lst       := list(Expression.integerValue(e) for e in range.elements);
            sub_iter  := if isSome(map) then subIterators(Util.getOption(map)) else {};
          then SIM_ITERATOR_LIST(name, lst, listLength(lst), sub_iter) :: sim_iter;

          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for incorrect iterator domain: " + Expression.toString(range)});
          then fail();
        end match;
      end for;
    end fromIterator;

    function subIterators
      "creates a list dependent sub iterators. the ranges can only be an array"
      input Iterator iter;
      output list<DependentIterator> sub_iter = {};
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
      ComponentRef name;
      Expression range;
    algorithm
      // sub iterators are not allowed to have sub iterators themselves
      (names, ranges, _) := Iterator.getFrames(iter);
      for tpl in listReverse(List.zip(names, ranges)) loop
        (name, range) := tpl;
        sub_iter := match range
          case Expression.ARRAY() then (name, range.elements) :: sub_iter;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for incorrect iterator domain: " + Expression.toString(range)});
          then fail();
        end match;
      end for;
    end subIterators;

    function names
      "the name of the iterator and of its dependent iterators"
      input SimIterator iter;
      output list<ComponentRef> names;
    algorithm
      names := match iter
        case SIM_ITERATOR_RANGE() then iter.name :: list(Util.tuple21(si) for si in iter.sub_iter);
        case SIM_ITERATOR_LIST()  then iter.name :: list(Util.tuple21(si) for si in iter.sub_iter);
        else {};
      end match;
    end names;

    function flatIndex
      "first + zero based flat index of the current iteration, and the number of iterations.
      The first iterator is the fastest like in the zero crossing loops of the C code.
      Only for literal ranges with step 1."
      input list<SimIterator> iters;
      input Integer first = 0;
      output Expression index = Expression.INTEGER(first);
      output Integer size = 1;
      output Boolean supported = true;
    protected
      ComponentRef name;
      Integer start, n, shift = first;
      list<Expression> terms = {};
    algorithm
      for iter in iters loop
        supported := match iter
          case SIM_ITERATOR_RANGE(name = name, start = Expression.INTEGER(start), step = Expression.INTEGER(1), size = Expression.INTEGER(n)) algorithm
            terms := (if size == 1 then Expression.fromCref(name) else Expression.MULTARY({Expression.INTEGER(size), Expression.fromCref(name)}, {}, Operator.makeMul(Type.INTEGER()))) :: terms;
            shift := shift - size * start;
            size := size * n;
          then true;
          else false;
        end match;
        if not supported then
          return;
        end if;
      end for;
      index := SimplifyExp.simplify(Expression.MULTARY(Expression.INTEGER(shift) :: listReverse(terms), {}, Operator.makeAdd(Type.INTEGER())));
    end flatIndex;

    function convert
      input SimIterator iter;
      output OldBackendDAE.SimIterator old_iter;
      function convertSubIterator
        input tuple<ComponentRef, array<Expression>> sub_iter;
        output tuple<DAE.ComponentRef, array<DAE.Exp>> old_sub_iter = (ComponentRef.toDAE(Util.tuple21(sub_iter)), listArray(list(Expression.toDAE(e) for e in Util.tuple22(sub_iter))));
      end convertSubIterator;
    algorithm
      old_iter := match iter
        case SIM_ITERATOR_RANGE() then OldBackendDAE.SIM_ITERATOR_RANGE(ComponentRef.toDAE(iter.name), Expression.toDAE(iter.start), Expression.toDAE(iter.step), Expression.toDAE(iter.stop), Expression.toDAE(iter.size), Expression.getInteger(iter.size, false), list(convertSubIterator(si) for si in iter.sub_iter));
        case SIM_ITERATOR_LIST()  then OldBackendDAE.SIM_ITERATOR_LIST(ComponentRef.toDAE(iter.name), iter.lst, iter.size, list(convertSubIterator(si) for si in iter.sub_iter));
      end match;
    end convert;
  end SimIterator;

  type DependentIterator = tuple<ComponentRef, array<Expression>> "represents a dependent sub iterator";

  uniontype SimBranch
    record SIM_BRANCH
      Expression condition;
      list<tuple<Expression, Expression>> body;
    end SIM_BRANCH;

    record SIM_BRANCH_STMT
      Expression condition;
      list<Statement> body;
    end SIM_BRANCH_STMT;

    function mapShallow
      input output SimBranch branch;
      input mapExp func;
    protected
      partial function mapExp
        input output Expression exp;
      end mapExp;
    algorithm
      branch := match branch
        case SIM_BRANCH() algorithm
          branch.body := list((func(Util.tuple21(tpl)), func(Util.tuple22(tpl))) for tpl in branch.body);
        then branch;
        case SIM_BRANCH_STMT() algorithm
          branch.body := list(Statement.mapExp(stmt, func) for stmt in branch.body);
        then branch;
        else branch;
      end match;
    end mapShallow;

    function toString
      input SimBranch branch;
      output String str;
    protected
      Expression lhs, rhs;
    algorithm
      str := match branch
        case SIM_BRANCH() algorithm
          str := if Expression.isEnd(branch.condition) then "\n" else "if " + Expression.toString(branch.condition) + " then\n";
          for tpl in branch.body loop
            (lhs, rhs) := tpl;
            str := str + "\t  " + Expression.toString(lhs) + " = " + Expression.toString(rhs) + "\n";
          end for;
        then str;
        case SIM_BRANCH_STMT() algorithm
          str := if Expression.isEnd(branch.condition) then "\n" else "when " + Expression.toString(branch.condition) + " then\n";
          str := str + List.toString(branch.body, function Statement.toString(indent = ""), List.Style.NEWLINE_TAB);
        then str;
        else "SIM BRANCH NOT KNOWN";
      end match;
    end toString;

    function fromIfBody
      input IfEquationBody if_body;
      output list<SimBranch> branches;
    protected
      list<tuple<Expression, Expression>> body = {};
      SimBranch branch;
    algorithm
      for eqn in listReverse(if_body.then_eqns) loop
        // ToDo: what if there are more complex things inside?
        body := (Util.getOption(Equation.getLHS(Pointer.access(eqn))), Util.getOption(Equation.getRHS(Pointer.access(eqn)))) :: body;
      end for;
      branch := SIM_BRANCH(if_body.condition, body);
      if isSome(if_body.else_if) then
        branches := branch :: fromIfBody(Util.getOption(if_body.else_if));
      else
        branches := {branch};
      end if;
    end fromIfBody;

    function fromWhenBody
      input WhenEquationBody when_body;
      output list<SimBranch> branches;
    protected
      SimBranch branch;
    algorithm
      branch := SIM_BRANCH_STMT(when_body.condition, list(WhenStatement.toStatement(stmt) for stmt in when_body.when_stmts));
      if isSome(when_body.else_when) then
        branches := branch :: fromWhenBody(Util.getOption(when_body.else_when));
      else
        branches := {branch};
      end if;
    end fromWhenBody;

    function convert
      input SimBranch branch;
      output OldSimCode.SimBranch old_branch;
    protected
      Option<DAE.Exp> old_condition;
      list<tuple<DAE.Exp, DAE.Exp>> old_body = {};
      Expression lhs, rhs;
    algorithm
      old_branch := match branch
        case SIM_BRANCH() algorithm
          old_condition := match branch.condition
            case Expression.END() then NONE();
            else SOME(Expression.toDAE(branch.condition));
          end match;

          for tpl in listReverse(branch.body) loop
            (lhs, rhs)  := tpl;
            old_body    := (Expression.toDAE(lhs), Expression.toDAE(rhs)) :: old_body;
          end for;

        then OldSimCode.SIM_BRANCH(
          condition = old_condition,
          body      = old_body);

        case SIM_BRANCH_STMT() algorithm
          old_condition := match branch.condition
            case Expression.END() then NONE();
            else SOME(whenEdge(Expression.toDAE(branch.condition)));
          end match;

        then OldSimCode.SIM_BRANCH_STMT(
          condition = old_condition,
          body      = ConvertDAE.convertStatements(branch.body));

        else fail();
      end match;
    end convert;

    function whenEdge
      "a when branch is active if one of its conditions became true"
      input output DAE.Exp cond;
    algorithm
      cond := match cond
        local
          DAE.ComponentRef cr;
          DAE.Type ty;
          list<DAE.Exp> conds;
        case DAE.CREF(componentRef = cr, ty = ty)
          then DAE.LBINARY(cond, DAE.AND(DAE.T_BOOL_DEFAULT), DAE.LUNARY(DAE.NOT(DAE.T_BOOL_DEFAULT), DAE.CREF(OldComponentReference.crefPrefixPre(cr), ty)));
        case DAE.ARRAY(array = conds) algorithm
          conds := list(whenEdge(c) for c in conds);
        then OldExpression.makeLBinary(conds, DAE.OR(DAE.T_BOOL_DEFAULT));
        else cond;
      end match;
    end whenEdge;
  end SimBranch;

  annotation(__OpenModelica_Interface="nbackend");
end NSimGenericCall;

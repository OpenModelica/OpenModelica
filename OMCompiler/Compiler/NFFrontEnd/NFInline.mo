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

encapsulated package NFInline

import Call = NFCall;
import Expression = NFExpression;

protected
import Binding = NFBinding;
import Component = NFComponent;
import ComponentRef = NFComponentRef;
import DAE;
import DAE.InlineType;
import Dimension = NFDimension;
import Flags;
import NFFunction.Function;
import NFInstNode.InstNode;
import NFInstNode.NodeHandle;
import NFPrefixes.Variability;
import Statement = NFStatement;
import Subscript = NFSubscript;
import Type = NFType;

public
function inlineCallExp
  "Inlines a call if it has an EarlyInline=true annotation, or always if
   forceInline is set to true."
  input Expression callExp;
  input Boolean forceInline = false;
  output Expression result;
algorithm
  result := match callExp
    local
      Call call;
      Boolean shouldInline;

    case Expression.CALL(call = call as Call.TYPED_CALL())
      algorithm
        shouldInline := match Call.inlineType(call)
          case DAE.InlineType.BUILTIN_EARLY_INLINE() then true;
          case DAE.InlineType.EARLY_INLINE()
            guard Flags.isSet(Flags.INLINE_FUNCTIONS) then true;
          case DAE.InlineType.NORM_INLINE() then forceInline or Flags.getConfigBool(Flags.FRONTEND_INLINE);
          else forceInline;
        end match;
      then
        if shouldInline then inlineCall(callExp, forceInline) else callExp;

    else callExp;
  end match;
end inlineCallExp;

function inlineCall
  input Expression callExp;
  input Boolean forceInline = false;
  output Expression exp;
protected
  Call call;
  Function fn;
  Expression arg;
  list<Expression> args;
  list<InstNode> inputs, locals;
  list<NodeHandle> outputs;
  list<Statement> body;
  Statement stmt;
  Binding binding;
  Boolean success;
  Option<Expression> record_exp;
algorithm
  Expression.CALL(call = call) := callExp;

  exp := match call
    // Record constructor
    case Call.TYPED_CALL(fn = fn, arguments = args)
        guard not InstNode.isEmpty(InstNode.fromHandle(fn.node)) and InstNode.isNamed(InstNode.parentScope(InstNode.fromHandle(fn.node)), "'constructor'")
      algorithm
        record_exp := getConstructorRecord(fn);

        if isNone(record_exp) then
          exp := callExp;
          return;
        end if;

        args := list(inlineCallExp(a, forceInline) for a in args);
      then
        replaceInputs(Util.getOption(record_exp), fn, args);

    // Normal function
    case Call.TYPED_CALL(fn = fn as Function.FUNCTION(inputs = inputs, outputs = outputs, locals = locals),
                         arguments = args)
      guard Function.hasSingleOrEmptyBody(fn)
      algorithm
        body := Function.getBody(fn);
        body := removeDeadCode(body);

        // This function can so far only handle functions with at most one
        // statement and output and no local variables.
        if listLength(body) > 1 or listLength(outputs) <> 1 or not listEmpty(locals) then
          exp := callExp;
          return;
        end if;

        if listEmpty(body) then
          binding := Component.getImplicitBinding(InstNode.component(InstNode.fromHandle(listHead(outputs))),
            InstNode.instanceParent(InstNode.fromHandle(listHead(outputs))));

          if not Binding.isBound(binding) then
            exp := callExp;
            return;
          end if;

          stmt := makeOutputStatement(InstNode.fromHandle(listHead(outputs)), binding);
        else
          stmt := convertToAssignment(listHead(body));
        end if;

        if not Statement.isAssignment(stmt) then
          exp := callExp;
          return;
        end if;

        (stmt, success) := replaceOutputInRhs(stmt, InstNode.fromHandle(listHead(outputs)));

        if not success then
          exp := callExp;
          return;
        end if;

        Error.assertion(listLength(inputs) == listLength(args),
          getInstanceName() + " got wrong number of arguments for " +
          AbsynUtil.pathString(Function.name(fn)), sourceInfo());

        try
          // TODO: Instead of repeating this for each input we should probably
          //       just build a lookup tree or hash table and go through the
          //       statement once.
          for i in inputs loop
            arg :: args := args;
            arg := inlineCallExp(arg, forceInline);
            stmt := Statement.mapExp(stmt,
              function Expression.map(func = function replaceCrefNode(node = i, value = arg)));
          end for;

          exp := getOutputExp(stmt, InstNode.fromHandle(listHead(outputs)));
          exp := Expression.expandLets(exp);
          exp := replaceFunctionalInputs(exp, fn, Call.arguments(call));
          exp := Expression.map(exp, function inlineCallExp(forceInline = forceInline));
          // the body is typed with the unknown input dimensions, e.g. Real[:]
          if Type.hasKnownSize(Call.typeOf(call)) and not Type.hasKnownSize(Expression.typeOf(exp)) then
            exp := Expression.setType(Call.typeOf(call), exp);
          end if;
        else
          exp := callExp;
        end try;
      then
        exp;

    else callExp;
  end match;
end inlineCall;

function getConstructorRecord
  "Returns the record that a record constructor function creates, in terms of
   its inputs. Returns NONE() if the bindings of the output do not define it."
  input Function fn;
  output Option<Expression> recordExp = NONE();
protected
  InstNode output_node;
  Binding binding;
  Expression exp;
algorithm
  if not (Function.hasSingleOrEmptyBody(fn) and listEmpty(Function.getBody(fn)) and listEmpty(fn.locals)) then
    return;
  end if;

  output_node := InstNode.fromHandle(listHead(fn.outputs));
  binding := Component.getImplicitBinding(InstNode.component(output_node), InstNode.fromHandle(fn.node));

  if Binding.hasExp(binding) then
    exp := Binding.getExp(binding);

    // The default value of a field can depend on other fields.
    if Expression.isRecord(exp) and not Expression.contains(exp, function isLocalCref(fn = fn)) then
      recordExp := SOME(exp);
    end if;
  end if;
end getConstructorRecord;

function replaceInputs
  "Replaces the inputs of a function by the arguments of a call of the function."
  input output Expression exp;
  input Function fn;
  input list<Expression> args;
protected
  Expression arg;
  list<Expression> rest_args = args;
algorithm
  for i in fn.inputs loop
    arg :: rest_args := rest_args;
    exp := Expression.map(exp, function replaceCrefNode(node = i, value = arg));
  end for;
end replaceInputs;

function replaceFunctionalInputs
  "Replaces the functional inputs of a function by the arguments of a call of the
   function, where the expression calls them or applies some of their arguments."
  input output Expression exp;
  input Function fn;
  input list<Expression> args;
protected
  Expression arg;
  list<Expression> rest_args = args;
algorithm
  for i in fn.inputs loop
    arg :: rest_args := rest_args;

    if Expression.isFunctionPointer(arg) then
      exp := Expression.map(exp, function replaceFunctionalInput(node = i, value = arg));
    end if;
  end for;
end replaceFunctionalInputs;

protected
function replaceFunctionalInput
  input output Expression exp;
  input InstNode node;
  input Expression value;
algorithm
  exp := match exp
    local
      Function fn;

    case Expression.PARTIAL_FUNCTION_APPLICATION()
      guard InstNode.refEqual(ComponentRef.node(exp.fn), node)
      then Function.replaceAppliedFunction(exp, value);

    case Expression.CALL(call = Call.TYPED_CALL(fn = fn))
      guard Function.isFunctionPointer(fn) and isFunctionOf(fn, node)
      then Function.replaceCalledFunction(exp.call, value);

    // The outputs of a replaced call are not boxed.
    case Expression.TUPLE_ELEMENT(tupleExp = Expression.CALL())
      guard Type.isBoxed(exp.ty)
      then Expression.tupleElement(exp.tupleExp, exp.index);

    case Expression.UNBOX()
      guard not Type.isBoxed(Expression.typeOf(exp.exp))
      then exp.exp;

    else exp;
  end match;
end replaceFunctionalInput;

function isLocalCref
  "Returns true for a reference to a variable that is not an input of the function."
  input Expression exp;
  input Function fn;
  output Boolean res;
protected
  InstNode node;
algorithm
  res := match exp
    case Expression.CREF(cref = ComponentRef.CREF())
      algorithm
        node := ComponentRef.node(ComponentRef.firstNonScope(exp.cref));
      then
        InstNode.isComponent(node) and not ComponentRef.isIterator(exp.cref) and
        Component.variability(InstNode.component(node)) > Variability.CONSTANT and
        not List.any(fn.inputs, function InstNode.refEqual(node1 = node));
    else false;
  end match;
end isLocalCref;

function isFunctionOf
  "Returns true if the function is the function of the given functional input."
  input Function fn;
  input InstNode node;
  output Boolean res = false;
algorithm
  for f in Function.getCachedFuncs(node) loop
    if InstNode.refEqual(InstNode.fromHandle(f.node), InstNode.fromHandle(fn.node)) then
      res := true;
      return;
    end if;
  end for;
end isFunctionOf;

function replaceOutputInRhs
  "The output has its default value when the assigned expression reads it."
  input output Statement stmt;
  input InstNode outputNode;
        output Boolean success = true;
protected
  Expression lhs, rhs;
  Type ty;
  DAE.ElementSource source;
  Binding binding;
algorithm
  Statement.ASSIGNMENT(lhs, rhs, ty, source) := stmt;

  if Expression.contains(rhs, function isCrefOfNode(node = outputNode)) then
    binding := Component.getImplicitBinding(InstNode.component(outputNode), InstNode.instanceParent(outputNode));
    success := Binding.isBound(binding);

    if success then
      rhs := Expression.map(rhs, function replaceCrefNode(node = outputNode, value = Binding.getExp(binding)));
      stmt := Statement.makeAssignment(lhs, rhs, ty, source);
    end if;
  end if;
end replaceOutputInRhs;

function isCrefOfNode
  input Expression exp;
  input InstNode node;
  output Boolean res;
algorithm
  res := match exp
    case Expression.CREF() then InstNode.refEqual(ComponentRef.node(ComponentRef.firstNonScope(exp.cref)), node);
    else false;
  end match;
end isCrefOfNode;

function replaceCrefNode
  input output Expression exp;
  input InstNode node;
  input Expression value;
protected
  Type ty, repl_ty;
algorithm
  exp := match exp
    case Expression.CREF()
      guard InstNode.refEqual(ComponentRef.node(ComponentRef.firstNonScope(exp.cref)), node)
      then replaceCrefNode2(exp.cref, node, value);

    else exp;
  end match;

  // Replace expressions in dimensions too.
  ty := Expression.typeOf(exp);
  repl_ty := Type.mapDims(ty, function replaceDimExp(node = node, value = value));

  if not referenceEq(ty, repl_ty) then
    exp := Expression.setType(repl_ty, exp);
  end if;
end replaceCrefNode;

function replaceCrefNode2
  input ComponentRef cref;
  input InstNode node;
  input output Expression value;
protected
algorithm
  if not InstNode.refEqual(node, ComponentRef.node(cref)) then
    value := replaceCrefNode2(ComponentRef.rest(cref), node, value);
    value := Expression.recordElement(ComponentRef.nodeName(cref), value);
  end if;

  value := Expression.applySubscripts(ComponentRef.getSubscripts(cref), value);
end replaceCrefNode2;

function replaceDimExp
  input output Dimension dim;
  input InstNode node;
  input Expression value;
algorithm
  dim := match dim
    local
      Expression exp;

    case Dimension.EXP()
      algorithm
        exp := Expression.map(dim.exp, function replaceCrefNode(node = node, value = value));
      then
        Dimension.fromExp(exp, dim.var);

    else dim;
  end match;
end replaceDimExp;

function removeDeadCode
  input output list<Statement> body;
algorithm
  // Everything after a 'return' can be removed, but for inlining we only care
  // if we can remove everything after the first statement.
  if listLength(body) > 1 and Statement.isReturn(listGet(body, 2)) then
    body := {listHead(body)};
  end if;
end removeDeadCode;

function convertToAssignment
  "Converts a statement into an assignment statement."
  input Statement stmt;
  output Statement outStmt;
algorithm
  outStmt := match stmt
    case Statement.IF() then convertIfToAssignment(stmt);
    else stmt;
  end match;
end convertToAssignment;

function convertIfToAssignment
  "Converts an if-statement where all branches assign the same variable into an
   assignment with an if-expression. Ex:
     if x > 1 then
       y := 1;
     else
       y := 2;
     end if;
     =>
     y := if x > 1 then 1 else 2;
  "
  input output Statement stmt;
protected
  list<tuple<Expression, list<Statement>>> branches;
  Expression cond, if_exp, output_exp, lhs, rhs;
  Type ty = Type.UNKNOWN();
  list<Statement> body;
  Statement s;
  DAE.ElementSource source;
algorithm
  Statement.IF(branches = branches, source = source) := stmt;
  (cond, body) :: branches := listReverse(branches);

  // The if-statement must have an else-branch.
  if not listEmpty(branches) and not Expression.isTrue(cond) then
    return;
  end if;

  // The body of the else branch must have exactly one statement.
  if listLength(body) <> 1 then
    return;
  end if;

  // The statement must be, or be convertible to, an assignment.
  s := convertToAssignment(listHead(body));

  if not Statement.isAssignment(s) then
    return;
  end if;

  Statement.ASSIGNMENT(lhs = output_exp, rhs = if_exp) := s;

  for b in branches loop
    (cond, body) :: branches := branches;

    // Each branch must be a single assignment.
    if listLength(body) <> 1 then
      return;
    end if;

    s := convertToAssignment(listHead(body));

    if not Statement.isAssignment(s) then
      return;
    end if;

    Statement.ASSIGNMENT(lhs = lhs, rhs = rhs, ty = ty) := s;

    // Check that all branches have the same lhs.
    if not Expression.isEqual(lhs, output_exp) then
      return;
    end if;

    if_exp := Expression.IF(ty, cond, rhs, if_exp);
  end for;

  stmt := Statement.ASSIGNMENT(output_exp, if_exp, ty, source);
end convertIfToAssignment;

function makeOutputStatement
  input InstNode outputNode;
  input Binding binding;
  output Statement stmt;
protected
  Expression cref_exp;
algorithm
  cref_exp := Expression.fromCref(ComponentRef.fromNode(outputNode, Type.UNKNOWN()));
  stmt := Statement.makeAssignment(cref_exp, Binding.getExp(binding), Type.UNKNOWN(), DAE.emptyElementSource);
end makeOutputStatement;

function getOutputExp
  input Statement stmt;
  input InstNode outputNode;
  output Expression exp;
algorithm
  exp := match stmt
    local
      ComponentRef cr, rest_cr;

    case Statement.ASSIGNMENT(lhs = Expression.CREF(
        cref = cr as ComponentRef.CREF(subscripts = {}, restCref = rest_cr)))
      guard InstNode.refEqual(outputNode, ComponentRef.node(cr)) and
            not ComponentRef.isFromCref(rest_cr)
      then stmt.rhs;

    // The statement assigns only a part of the output.
    else fail();
  end match;
end getOutputExp;

annotation(__OpenModelica_Interface="nf_frontend");
end NFInline;

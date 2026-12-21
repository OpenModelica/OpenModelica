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

encapsulated package NFSimplifyExp

import Expression = NFExpression;
import Operator = NFOperator;
import Type = NFType;
import Call = NFCall;
import Subscript = NFSubscript;
import NFOperator.Op;
import NFPrefixes.{Variability, Purity};
import NFInstNode.InstNode;

protected

import Dimension = NFDimension;
import Ceval = NFCeval;
import NFCeval.EvalTarget;
import NFFunction.Function;
import ComponentRef = NFComponentRef;
import ExpandExp = NFExpandExp;
import TypeCheck = NFTypeCheck;
import Absyn;
import AbsynUtil;
import ErrorExt;
import Flags;
import Debug;
import Array;
import List;
import MetaModelica.Dangerous.{listReverseInPlace, arrayGetNoBoundsChecking};
import UnorderedMap;

constant Integer MAX_CHAIN_TERMS = 32
  "Same limit as Expression.MAX_SUM_CHAIN, for the n-ary node.";

public

function simplifyDump
  "wrapper function for simplification to allow dumping before and afterwards"
  input Expression exp;
  input Boolean includeScope;
  output Expression res;
  input String name = "";
  input String indent = "";
algorithm
  res := simplify(exp, includeScope);
  if Flags.isSet(Flags.DUMP_SIMPLIFY) and not Expression.isEqual(exp, res) then
    print(indent + "### dumpSimplify | " + name + " ###\n");
    print(indent + "[BEFORE] " + Expression.toString(exp) + "\n");
    print(indent + "[AFTER ] " + Expression.toString(res) + "\n\n");
  end if;
end simplifyDump;

function simplify
  input output Expression exp;
  input Boolean includeScope = false;
protected
  Type old, new;
algorithm
  exp := match exp
    case Expression.CREF()
      algorithm
        exp.cref := ComponentRef.simplifySubscripts(exp.cref);
        exp.ty := ComponentRef.getSubscriptedType(exp.cref, includeScope);
      then
        exp;

    case Expression.ARRAY()
      guard not exp.literal
      algorithm
        exp.elements := Array.map(exp.elements, function simplify(includeScope = false));
      then
        exp;

    case Expression.RANGE()
      then simplifyRange(exp);

    case Expression.RECORD()
      algorithm
        exp.elements := list(simplify(e) for e in exp.elements);
      then
        exp;

    case Expression.CALL()              then simplifyCall(exp);
    case Expression.SIZE()              then simplifySize(exp);
    case Expression.MULTARY()           then simplifyMultary(exp);
    case Expression.BINARY()            then simplifyBinary(exp);
    case Expression.UNARY()             then simplifyUnary(exp);
    case Expression.LBINARY()           then simplifyLogicBinary(exp);
    case Expression.LUNARY()            then simplifyLogicUnary(exp);
    case Expression.RELATION()          then simplifyRelation(exp);
    case Expression.IF()                then simplifyIf(exp);
    case Expression.LET()               then simplifyLet(exp);
    case Expression.CAST()              then Expression.typeCast(simplify(exp.exp), exp.ty);
    case Expression.UNBOX()             then Expression.unbox(simplify(exp.exp));
    case Expression.SUBSCRIPTED_EXP()   then simplifySubscriptedExp(exp);
    case Expression.TUPLE_ELEMENT()     then simplifyTupleElement(exp);
    case Expression.RECORD_ELEMENT()    then simplifyRecordElement(exp);
    case Expression.BOX()               then Expression.box(simplify(exp.exp));
    case Expression.MUTABLE()           then simplify(Mutable.access(exp.exp));
    case Expression.INSTANCE_NAME()     then Ceval.evalGetInstanceName(exp.scope);

    case Expression.PARTIAL_FUNCTION_APPLICATION()
      algorithm
        exp.args := list(simplify(a) for a in exp.args);
      then
        exp;

                                        else exp;
  end match;

  // simplify dimensions
  old := Expression.typeOf(exp);
  new := Type.simplify(old);
  if not referenceEq(old, new) then
    exp := Expression.setType(new, exp);
  end if;
end simplify;

function simplifyRange
  input Expression range;
  output Expression exp;
protected
  Expression start_exp1, stop_exp1, start_exp2, stop_exp2;
  Option<Expression> step_exp1, step_exp2;
  Type ty, ty2;
algorithm
  Expression.RANGE(ty = ty, start = start_exp1, step = step_exp1, stop = stop_exp1) := range;

  start_exp2 := simplify(start_exp1);
  step_exp2 := Util.applyOption(step_exp1, function simplify(includeScope = false));
  stop_exp2 := simplify(stop_exp1);
  ty2 := Type.simplify(ty);

  if referenceEq(start_exp1, start_exp2) and
     referenceEq(step_exp1, step_exp2) and
     referenceEq(stop_exp1, stop_exp2) and
     referenceEq(ty, ty2) then
    exp := range;
  else
    if not Type.isResizable(ty) then
      ty := TypeCheck.keepRangeSize(
        TypeCheck.getRangeType(start_exp2, step_exp2, stop_exp2,
          Type.arrayElementType(ty), Absyn.dummyInfo), ty);
    else
      ty := ty2;
    end if;
    exp := Expression.RANGE(ty, start_exp2, step_exp2, stop_exp2);
  end if;
end simplifyRange;

function simplifyCall
  input output Expression callExp;
protected
  Call call;
  list<Expression> args;
  Boolean builtin, is_pure, scalarize;
  list<tuple<InstNode, Expression>> lets = {};
algorithm
  Expression.CALL(call = call) := callExp;

  callExp := match call
    case Call.TYPED_CALL(arguments = args) guard not Call.isExternal(call)
      algorithm
        if Flags.isSet(Flags.NF_EXPAND_FUNC_ARGS) then
          args := list(if Expression.hasArrayCall(arg) then arg else ExpandExp.expand(arg) for arg in args);
        end if;

        args := list(simplify(arg) for arg in args);
        call.arguments := args;
        builtin := Function.isBuiltin(call.fn);
        is_pure := not Function.isImpure(call.fn);

        // Use Ceval for builtin pure functions with literal arguments.
        if builtin then
          scalarize := Flags.isSet(Flags.NF_SCALARIZE);

          if is_pure then
            (args, lets) := List.mapFold(args, liftLets, {});
            call.arguments := args;
          end if;

          if is_pure and List.all(args, Expression.isLiteral) and (scalarize or Type.isScalar(call.ty)) then
            try
              callExp := Ceval.evalCall(call, NFCeval.noTarget);
            else
              callExp := Expression.CALL(call);
            end try;
          else
            callExp := simplifyBuiltinCall(Function.nameConsiderBuiltin(call.fn), args, call, expand = scalarize);
          end if;

          callExp := wrapLets(callExp, lets);
        elseif Flags.isSet(Flags.NF_EVAL_CONST_ARG_FUNCS) and is_pure and List.all(args, Expression.isLiteral) then
          callExp := simplifyCall2(call);
        else
          callExp := Expression.CALL(call);
        end if;
      then
        callExp;

    case Call.TYPED_CALL(arguments = args)
      algorithm
        args := list(simplify(arg) for arg in args);
        call.arguments := args;
      then
        Expression.CALL(call);

    case Call.TYPED_ARRAY_CONSTRUCTOR() then simplifyArrayConstructor(call);
    case Call.TYPED_REDUCTION() then simplifyReduction(call);
    else callExp;
  end match;
end simplifyCall;

function simplifyCall2
  input Call call;
  output Expression outExp;
algorithm
  ErrorExt.setCheckpoint(getInstanceName());

  try
    outExp := Ceval.evalCall(call, NFCeval.noTarget);
    ErrorExt.delCheckpoint(getInstanceName());
  else
    if Flags.isSet(Flags.FAILTRACE) then
      ErrorExt.delCheckpoint(getInstanceName());
      Debug.traceln("- " + getInstanceName() + " failed to evaluate " + Call.toString(call) + "\n");
    else
      ErrorExt.rollBack(getInstanceName());
    end if;

    outExp := Expression.CALL(call);
  end try;
end simplifyCall2;

function simplifyBuiltinCall
  input Absyn.Path name;
  input list<Expression> args;
  input Call call;
  input Boolean expand;
  output Expression exp;
algorithm
  exp := match AbsynUtil.pathFirstIdent(name)
    case "cat" algorithm
      if(not Flags.getConfigBool(Flags.NEW_BACKEND) or List.all(args, Expression.isLiteral)) then
        exp := ExpandExp.expandBuiltinCat(args, call, false);
      else
        exp := simplifyCat(args, call);
      end if;
    then exp;

    case "pre" then match args
      case {exp as Expression.BOOLEAN()} then exp;
      else Expression.CALL(call);
    end match;

    case "delay"            then simplifyDelay(args, call);
    case "div"              then simplifyDiv(args, call);
    case "der"              then simplifyDer(listHead(args), call);
    case "fill"             then simplifyFill(listHead(args), listRest(args), call, expand);
    case "homotopy"         then simplifyHomotopy(args, call);
    case "max"              then simplifyMinMax(args, call, isMin = false);
    case "min"              then simplifyMinMax(args, call, isMin = true);
    case "ones"             then simplifyFill(Expression.INTEGER(1), args, call, expand);
    case "product"          then simplifySumProduct(listHead(args), call, expand, isSum = false);
    case "sum"              then simplifySumProduct(listHead(args), call, expand, isSum = true);
    case "transpose"        then simplifyTranspose(listHead(args), call, expand);
    case "vector"           then simplifyVector(listHead(args), call);
    case "zeros"            then simplifyFill(Expression.INTEGER(0), args, call, expand);
    case "semiLinear"       then simplifySemiLinear(args, call);
    case "$OMC$PositiveMax" then simplifyPositiveMax(args, call);
    case "$OMC$inStreamDiv" then simplifyInStreamDiv(args, call);
    case "OpenModelica_uriToFilename" then simplifyURIToFilename(listHead(args), call);

    else Expression.CALL(call);
  end match;
end simplifyBuiltinCall;

function simplifyDiv
  "div(x, 1) = x and div(x, -1) = -x for Integer x"
  input list<Expression> args;
  input Call call;
  output Expression exp;
protected
  Expression x, y;
algorithm
  exp := match args
    case {x, y} guard Type.isInteger(Expression.typeOf(x)) and Expression.isOne(y) then x;
    case {x, y} guard Type.isInteger(Expression.typeOf(x)) and Expression.isMinusOne(y) then simplify(Expression.negate(x));
    else Expression.CALL(call);
  end match;
end simplifyDiv;

function simplifyCat
  input list<Expression> args;
  input Call call;
  output Expression exp;
protected
  list<Expression> nonempty_args = list(arg for arg guard(not Expression.sizeZero(arg)) in args);
algorithm
  // first argument is always the dimension to concatenate over
  if listLength(nonempty_args) == 2 then
    // if there are two nonempty arguments, take the second as the other does not matter
    {_, exp} := nonempty_args;
  elseif listLength(nonempty_args) == 1 then
    // if there is only one nonempty argument, its the dimension, so return any of the empty arguments (first one here)
    _ :: exp :: _ := args;
  else
    // do nothing, just return original call without the empty arguments
    exp := Expression.CALL(Call.setArguments(call, nonempty_args));
  end if;
end simplifyCat;

function simplifySemiLinear
  input list<Expression> args;
  input Call call;
  output Expression exp;
protected
  Expression x, m1, m2;
  Type ty;
algorithm
  {x, m1, m2} := args;
  ty := Expression.typeOf(x);
  if Expression.isZero(x) or (Expression.isZero(m1) and Expression.isZero(m2)) then
    // both slopes x*m1, x*m2 return 0
    exp := Expression.makeZero(ty);
  elseif Expression.isEqual(m1, m2) then
    // both slopes x*m1, x*m2 are equal
    exp := Expression.BINARY(x, Operator.makeMul(ty), m1);
  else
    // no simplification, just return
    exp := Expression.CALL(call);
  end if;
end simplifySemiLinear;

function simplifyMinMax
  input list<Expression> args;
  input Call call;
  input Boolean isMin;
  output Expression exp;
protected
  Expression arg;
  Type ty;
algorithm
  if listLength(args) == 1 then
    arg := listHead(args);
    ty := Expression.typeOf(arg);

    if Type.isEmptyArray(ty) then
      ty := Type.arrayElementType(ty);
      exp := if isMin then Expression.makeMaxValue(ty) else
                           Expression.makeMinValue(ty);
    else
      exp := simplifyReducedArrayConstructor(arg, call);
    end if;
  else
    exp := Expression.CALL(call);
  end if;
end simplifyMinMax;

function simplifyPositiveMax
  "Simplifies internal `$OMC$PositiveMax`-call if min/max attributes allow it.
  This is needed because some min/max attributes are updated after alias removal."
  input list<Expression> args;
  input Call call;
  output Expression exp;
protected
  Expression flow_exp, eps;
algorithm
  {flow_exp, eps} := args;
  if Expression.isNonPositive(flow_exp) then
    // positiveMax(flow_exp, eps) = 0 if flow_exp <= 0
    exp := Expression.makeZero(Expression.typeOf(flow_exp));
  elseif Expression.isGreaterOrEqual(flow_exp, eps) then
    // positiveMax(flow_exp, eps) = flow_exp if flow_exp >= eps
    exp := flow_exp;
  else
    exp := Expression.CALL(call);
  end if;
end simplifyPositiveMax;

function simplifyInStreamDiv
  "Simplifies internal `$OMC$inStreamDiv`-call if first argument is `0/0`."
  input list<Expression> args;
  input Call call;
  input Boolean removeStream = false;
  output Expression exp;
protected
  Expression stream_exp, fallback;
algorithm
  if listLength(args) == 2 then
    {stream_exp, fallback} := args;
  else
    Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because inStreamDiv needs to have exactly two arguments:\n  "
      + List.toString(args, Expression.toString)});
    fail();
  end if;

  if Expression.isNaN(stream_exp) then
    // inStreamDiv(0/0, fallback) = fallback
    exp := fallback;
  elseif removeStream then
    // inStreamDiv(stream_exp, fallback) = stream_exp in the general case
    exp := stream_exp;
  else
    exp := Expression.CALL(call);
  end if;
end simplifyInStreamDiv;

function removeStream
  "Removes all internal calls related to stream connectors,
  i.e. $OMC$inStreamDiv and $OMC$PositiveMax."
  input output Expression exp;
algorithm
  exp := Expression.mapReverse(exp, removeInStreamDiv);
end removeStream;

function removeInStreamDiv
  input output Expression exp;
algorithm
  exp := match exp
    local
      Call call;
      Expression arg;
      list<Expression> rest;

    case Expression.CALL(call = call as Call.TYPED_CALL(arguments = arg::rest))
      guard("$OMC$inStreamDiv" == AbsynUtil.pathFirstIdent(Function.nameConsiderBuiltin(call.fn)))
      algorithm
        arg := simplify(Expression.map(arg, removePositiveMax), true);
      then simplifyInStreamDiv(arg :: rest, call, true);
    else exp;
  end match;
end removeInStreamDiv;

function removePositiveMax
  input output Expression exp;
algorithm
  exp := match exp
    local
      Call call;
      Expression res, arg;

    case Expression.CALL(call = call as Call.TYPED_CALL(arguments = arg::_))
      guard "$OMC$PositiveMax" == AbsynUtil.pathFirstIdent(Function.nameConsiderBuiltin(call.fn))
      algorithm
        // positiveMax(flow_exp, eps) = max(flow_exp, eps) in the general case
        res := Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.MAX_REAL,
          args        = call.arguments,
          variability = Expression.variability(arg),
          purity      = NFPrefixes.Purity.PURE
        ));
      then res;
    else exp;
  end match;
end removePositiveMax;

function simplifySumProduct
  input Expression arg;
  input Call call;
  input Boolean expand;
  input Boolean isSum;
  output Expression exp;
protected
  Boolean expanded;
  list<Expression> args;
  Type ty, ety;
  Operator op;
algorithm
  ty := Expression.typeOf(arg);

  if Type.isEmptyArray(ty) then
    ety := Type.arrayElementType(ty);
    exp := if isSum then Expression.makeZero(ety) else Expression.makeOne(ety);
  elseif expand then
    (exp, expanded) := ExpandExp.expand(arg);

    if expanded then
      args := Expression.arrayScalarElements(exp);
      ety := Type.arrayElementType(ty);

      if listEmpty(args) then
        exp := if isSum then Expression.makeZero(ety) else Expression.makeOne(ety);
      else
        op := if isSum then Operator.makeAdd(ety) else
                            Operator.makeMul(ety);
        exp := Expression.MULTARY(args, {}, op);
        exp := simplify(exp);
      end if;
    else
      exp := simplifyReducedArrayConstructor(arg, call);
    end if;
  else
    exp := simplifyReducedArrayConstructor(arg, call);
  end if;
end simplifySumProduct;

function simplifyReducedArrayConstructor
  input Expression arg;
  input Call call;
  output Expression exp;
algorithm
  exp := match arg
    local
      Call arr_call;
      Function fn;
      Type ty;
      Variability var;
      Purity purity;

    case Expression.CALL(call = arr_call as Call.TYPED_ARRAY_CONSTRUCTOR())
      guard Type.dimensionCount(arr_call.ty) == listLength(arr_call.iters)
      algorithm
        Call.TYPED_CALL(fn = fn, ty = ty, var = var, purity = purity) := call;
      then
        Expression.CALL(Call.makeTypedReduction(fn, ty, var, purity, arr_call.exp, arr_call.iters, Absyn.dummyInfo));

    case Expression.LET()
      algorithm
        exp := simplifyReducedArrayConstructor(arg.body, call);
      then
        match exp
          case Expression.CALL(call = Call.TYPED_REDUCTION()) then Expression.LET(arg.node, arg.binding, exp);
          else Expression.CALL(call);
        end match;

    else Expression.CALL(call);
  end match;
end simplifyReducedArrayConstructor;

function simplifyTranspose
  input Expression arg;
  input Call call;
  input Boolean expand;
  output Expression exp;
protected
  Expression e;
algorithm
  e := if not expand or Expression.hasArrayCall(arg) then arg else ExpandExp.expand(arg);

  exp := match e
    case Expression.ARRAY()
      guard Array.all(e.elements, Expression.isArray)
      then Expression.transposeArray(e);

    else Expression.CALL(call);
  end match;
end simplifyTranspose;

function simplifyVector
  input Expression arg;
  input Call call;
  output Expression exp;
protected
  list<Expression> expl;
  Boolean is_literal;
  Type ty;
algorithm
  expl := Expression.arrayScalarElements(arg);
  is_literal := Expression.isLiteral(arg);

  if is_literal then
    // Ranges count as literals, make sure they're expanded.
    expl := ExpandExp.expandList(expl);
  end if;

  if is_literal or List.all(expl, Expression.isScalar) then
    ty := Type.arrayElementType(Expression.typeOf(arg));
    exp := Expression.makeExpArray(listArray(expl), ty);
  else
    exp := Expression.CALL(call);
  end if;
end simplifyVector;

function simplifyFill
  input Expression fillArg;
  input list<Expression> dimArgs;
  input Call call;
  input Boolean expand;
  output Expression exp;
algorithm
  if List.all(dimArgs, Expression.isLiteral) and expand then
    exp := Expression.fillArgs(fillArg, dimArgs);
  else
    exp := Expression.CALL(call);
  end if;
end simplifyFill;

function simplifyHomotopy
  input list<Expression> args;
  input Call call;
  output Expression exp;
algorithm
  exp := match Flags.getConfigString(Flags.REPLACE_HOMOTOPY)
    case "actual" then listHead(args);
    case "simplified" then listHead(listRest(args));
    else Expression.CALL(call);
  end match;
end simplifyHomotopy;

function simplifyDelay
  input list<Expression> args;
  input Call call;
  output Expression callExp;
protected
  Expression exp, delayTime;
algorithm
  exp :: delayTime :: _ := args;

  if Expression.variability(delayTime) <= Variability.PARAMETER then
    delayTime := Ceval.tryEvalExp(delayTime);

    if Expression.isZero(delayTime) then
      callExp := exp;
      return;
    end if;
  end if;

  callExp := Expression.CALL(call);
end simplifyDelay;

function simplifyDer
  input Expression arg;
  input Call call;
  output Expression exp;
algorithm
  if Call.variability(call) < Variability.DISCRETE then
    exp := Expression.makeZero(Expression.typeOf(arg));
  else
    exp := Expression.CALL(call);
  end if;
end simplifyDer;

function simplifyArrayConstructor
  input Call call;
  output Expression outExp;
protected
  Type ty;
  Variability var;
  Purity pur;
  Expression exp, e;
  list<tuple<InstNode, Expression>> iters;
  InstNode iter;
  Dimension dim;
  Integer dim_size;
  Boolean expanded;
algorithm
  Call.TYPED_ARRAY_CONSTRUCTOR(ty, var, pur, exp, iters) := call;
  iters := list((Util.tuple21(i), simplify(Util.tuple22(i))) for i in iters);

  try
    {(iter, e)} := iters;
    Type.ARRAY(dimensions = {dim}) := Expression.typeOf(e);
    dim_size := Dimension.size(dim);

    if dim_size == 0 then
      // Result is Array[0], return empty array expression.
      outExp := Expression.makeEmptyArray(ty);
    elseif dim_size == 1 then
      // Result is Array[1], return array with the single element.
      e := ExpandExp.expand(e);
      e := Expression.arrayScalarElement(e);
      exp := Expression.replaceIterator(exp, iter, e);
      exp := Expression.makeArray(ty, listArray({exp}));
      outExp := simplify(exp);
    elseif Expression.isLiteral(e) and isIteratorSubscriptedArray(exp, iter) then
      // If the iterator is only used to subscript array expressions like
      // {{1, 2, 3}[i] for i in 1:3}, then we might as well expand it.
      (outExp, expanded) := ExpandExp.expandArrayConstructor(exp, ty, iters);

      if expanded then
        outExp := simplify(outExp);
      end if;
    else
      fail();
    end if;
  else
    exp := simplify(exp);
    ty := Type.simplify(ty);
    outExp := Expression.CALL(Call.TYPED_ARRAY_CONSTRUCTOR(ty, var, pur, exp, iters));
  end try;
end simplifyArrayConstructor;

function isIteratorSubscriptedArray
  input Expression exp;
  input InstNode iterator;
  output Boolean res;
algorithm
  res := match exp
    case Expression.SUBSCRIPTED_EXP()
      then Expression.isArray(exp.exp) and
           List.all(exp.subscripts, function Subscript.equalsIterator(iterator = iterator));
    else false;
  end match;
end isIteratorSubscriptedArray;

function simplifyReduction
  input Call call;
  output Expression outExp;
algorithm
  outExp := match call
    local
      Expression exp, e;
      list<tuple<InstNode, Expression>> iters;
      InstNode iter;
      Dimension dim;
      Integer dim_size;

    case Call.TYPED_REDUCTION()
      algorithm
        iters := list((Util.tuple21(i), simplify(Util.tuple22(i))) for i in call.iters);
      then matchcontinue iters
        case {(iter, e)}
          algorithm
            Type.ARRAY(dimensions = {dim}) := Expression.typeOf(e);
            dim_size := Dimension.size(dim);

            if dim_size == 0 then
              // Iteration range is empty, return default value for reduction.
              SOME(outExp) := call.defaultExp;
            elseif dim_size == 1 then
              // Iteration range is one, return reduction expression with iterator value applied.
              e := ExpandExp.expand(e);
              e := Expression.arrayScalarElement(e);
              outExp := Expression.replaceIterator(call.exp, iter, e);
              outExp := simplify(outExp);
            else
              fail();
            end if;
          then
            outExp;

        case _
          guard call.var <= Variability.STRUCTURAL_PARAMETER
          then Ceval.tryEvalExp(Expression.CALL(call));

        case _
          guard Flags.isSet(Flags.NF_SCALARIZE)
          then simplifyReduction2(AbsynUtil.pathString(Function.name(call.fn)), call.exp, iters);

        else
          algorithm
            call.exp := simplify(call.exp);
            call.iters := iters;
          then
            Expression.CALL(call);

      end matchcontinue;
  end match;
end simplifyReduction;

function simplifyReduction2
  input String name;
  input Expression exp;
  input list<tuple<InstNode, Expression>> iterators;
  output Expression outExp;
protected
  InstNode iter;
  Expression range, default_exp;
  list<tuple<InstNode, Expression>> iters = {};
  Type ty;
  Operator op;
algorithm
  ty := Expression.typeOf(exp);
  // Operator records are problematic since the start value isn't simplified
  // away currently.
  false := Type.isRecord(Type.arrayElementType(ty));

  (default_exp, op) := match name
    case "sum" then (Expression.makeZero(ty), Operator.makeAdd(ty));
    case "product" then (Expression.makeOne(ty), Operator.makeMul(ty));
  end match;

  for i in iterators loop
    (iter, range) := i;
    (range, true) := ExpandExp.expand(range);
    iters := (iter, range) :: iters;
  end for;

  outExp := Expression.foldReduction(simplify(exp), listReverseInPlace(iters),
    default_exp, function simplify(includeScope = false), function simplifyBinaryOp(op = op));
end simplifyReduction2;

function simplifyLet
  input Expression letExp;
  output Expression exp;
protected
  InstNode node;
  Expression binding, body;
algorithm
  Expression.LET(node, binding, body) := letExp;
  binding := simplify(binding);

  if isCrefTuple(binding) then
    exp := match body
      case Expression.TUPLE()
        algorithm
          body.elements := list(simplify(Expression.replaceIterator(e, node, binding)) for e in body.elements);
        then
          body;
      else simplify(Expression.replaceIterator(body, node, binding));
    end match;
  elseif Expression.isLiteral(binding) or Expression.isCref(binding) then
    exp := simplify(Expression.replaceIterator(body, node, binding));
  else
    body := simplify(body);

    exp := match body
      local
        Call call;
        ComponentRef cref;

      // a fill that is not expanded evaluates its value one time
      case Expression.CALL(call = call as Call.TYPED_CALL(arguments = Expression.CREF(cref = cref) :: _))
        guard Call.isNamed(call, "fill") and InstNode.refEqual(ComponentRef.node(cref), node)
        then Expression.replaceIterator(body, node, binding);

      case _ guard Expression.containsIterator(body, node) then Expression.LET(node, binding, body);
      else body;
    end match;
  end if;
end simplifyLet;

function isCrefTuple
  input Expression exp;
  output Boolean res;
algorithm
  res := match exp
    case Expression.TUPLE() then List.all(exp.elements, Expression.isCref);
    else false;
  end match;
end isCrefTuple;

function liftLets
  "Removes the let expressions around an operand. op(let v = e in b) is
   let v = e in op(b), as an operand is always evaluated and v is unique,
   and the operation can then expand b without copies of e."
  input output Expression exp;
  input output list<tuple<InstNode, Expression>> lets "The innermost first.";
protected
  Boolean is_let = true;
algorithm
  while is_let loop
    (exp, lets, is_let) := match exp
      case Expression.LET() then (exp.body, (exp.node, exp.binding) :: lets, true);
      else (exp, lets, false);
    end match;
  end while;
end liftLets;

function wrapLets
  input output Expression exp;
  input list<tuple<InstNode, Expression>> lets "The innermost first.";
protected
  InstNode node;
  Expression binding;
algorithm
  for l in lets loop
    (node, binding) := l;

    if Expression.containsIterator(exp, node) then
      exp := Expression.LET(node, binding, exp);
    end if;
  end for;
end wrapLets;

function simplifySize
  input output Expression sizeExp;
algorithm
  sizeExp := match sizeExp
    local
      Expression exp, index;
      list<Dimension> dims;

    case Expression.SIZE(exp, SOME(index))
      algorithm
        index := simplify(index);

        if Expression.isLiteral(index) then
          exp := simplifySizeDim(exp, Expression.toInteger(index));
        else
          exp := Expression.SIZE(exp, SOME(index));
        end if;
      then
        exp;

    case Expression.SIZE()
      algorithm
        dims := Type.arrayDims(Expression.typeOf(sizeExp.exp));

        if List.all(dims, function Dimension.isKnown(allowExp = true)) then
          exp := Expression.makeArray(Type.ARRAY(Type.INTEGER(), {Dimension.fromInteger(listLength(dims))}),
                                      listArray(list(Dimension.sizeExp(d) for d in dims)));
        else
          exp := sizeExp;
        end if;
      then
        exp;

  end match;
end simplifySize;

function simplifySizeDim
  "Returns size(exp, index). If the dimension is not known, the size is taken
   from a part of exp when possible, so that exp is not evaluated only to get
   its size."
  input Expression exp;
  input Integer index;
  output Expression sizeExp;
protected
  list<Dimension> dims;
  Dimension dim;
algorithm
  dims := Type.arrayDims(Expression.typeOf(exp));

  if index < 1 or index > listLength(dims) then
    sizeExp := Expression.SIZE(exp, SOME(Expression.INTEGER(index)));
    return;
  end if;

  dim := listGet(dims, index);

  if Dimension.isKnown(dim) then
    sizeExp := Expression.INTEGER(Dimension.size(dim));
    return;
  end if;

  sizeExp := match exp
    case Expression.CREF() then simplifySizeCref(exp, index);
    case Expression.SUBSCRIPTED_EXP()
      then simplifySizeSubscripted(exp.exp, exp.subscripts, index, exp);
    case Expression.BINARY() then simplifySizeBinary(exp, index);
    case Expression.MULTARY() then simplifySizeMultary(exp, index);
    case Expression.UNARY() then simplifySizeDim(exp.exp, index);
    case Expression.CAST() then simplifySizeDim(exp.exp, index);
    case Expression.RANGE() guard Dimension.isKnown(dim, allowExp = true)
      then simplify(Dimension.sizeExp(dim));
    // The dimensions of a call's type are in terms of its arguments.
    case Expression.CALL(call = Call.TYPED_CALL()) guard Dimension.isKnown(dim, allowExp = true)
      then simplify(Dimension.sizeExp(dim));
    else Expression.SIZE(exp, SOME(Expression.INTEGER(index)));
  end match;
end simplifySizeDim;

function simplifySizeCref
  input Expression crefExp;
  input Integer index;
  output Expression sizeExp;
protected
  ComponentRef cref, stripped_cref;
  list<Subscript> subs;
algorithm
  Expression.CREF(cref = cref) := crefExp;
  (stripped_cref, subs) := ComponentRef.stripSubscripts(cref);

  if not listEmpty(subs) and
     Type.dimensionCount(Type.subscript(ComponentRef.nodeType(cref), subs)) ==
     Type.dimensionCount(Expression.typeOf(crefExp)) then
    sizeExp := simplifySizeSubscripted(Expression.fromCref(stripped_cref), subs, index, crefExp);
  else
    sizeExp := Expression.SIZE(crefExp, SOME(Expression.INTEGER(index)));
  end if;
end simplifySizeCref;

function simplifySizeSubscripted
  "Returns the size of dimension index of exp[subs]."
  input Expression exp;
  input list<Subscript> subs;
  input Integer index;
  input Expression subscriptedExp;
  output Expression sizeExp;
protected
  Integer i = 0, dim_index = 0;
algorithm
  for sub in subs loop
    dim_index := dim_index + 1;

    if not (Subscript.isIndex(sub) or Subscript.isSplitIndex(sub)) then
      i := i + 1;

      if i == index then
        sizeExp := match sub
          case Subscript.SLICE() then simplifySizeDim(sub.slice, 1);
          case Subscript.WHOLE() then simplifySizeDim(exp, dim_index);
          else Expression.SIZE(subscriptedExp, SOME(Expression.INTEGER(index)));
        end match;
        return;
      end if;
    end if;
  end for;

  sizeExp := simplifySizeDim(exp, dim_index + index - i);
end simplifySizeSubscripted;

function simplifySizeBinary
  input Expression binaryExp;
  input Integer index;
  output Expression sizeExp;
protected
  Expression e1, e2;
  Operator op;
  Boolean is_array1, is_array2;
algorithm
  Expression.BINARY(exp1 = e1, operator = op, exp2 = e2) := binaryExp;
  is_array1 := Type.isArray(Expression.typeOf(e1));
  is_array2 := Type.isArray(Expression.typeOf(e2));

  if op.op == Op.MATRIX_PRODUCT or op.op == Op.MUL_MATRIX_VECTOR or op.op == Op.MUL_VECTOR_MATRIX then
    if index == 1 and Type.dimensionCount(Expression.typeOf(e1)) == 2 then
      sizeExp := simplifySizeDim(e1, 1);
    elseif Type.dimensionCount(Expression.typeOf(e2)) == 2 then
      sizeExp := simplifySizeDim(e2, 2);
    else
      sizeExp := Expression.SIZE(binaryExp, SOME(Expression.INTEGER(index)));
    end if;
  elseif is_array1 and is_array2 then
    sizeExp := simplifySizeOfAny({e1, e2}, index);
  elseif is_array1 then
    sizeExp := simplifySizeDim(e1, index);
  elseif is_array2 then
    sizeExp := simplifySizeDim(e2, index);
  else
    sizeExp := Expression.SIZE(binaryExp, SOME(Expression.INTEGER(index)));
  end if;
end simplifySizeBinary;

function simplifySizeMultary
  input Expression multaryExp;
  input Integer index;
  output Expression sizeExp;
protected
  list<Expression> args, inv_args, all_args;
  Operator op;
algorithm
  Expression.MULTARY(arguments = args, inv_arguments = inv_args, operator = op) := multaryExp;
  all_args := listAppend(args, inv_args);

  if (op.op == Op.ADD or op.op == Op.ADD_EW or op.op == Op.MUL_EW) and
     not listEmpty(all_args) and not List.any(all_args, Expression.isScalar) then
    sizeExp := simplifySizeOfAny(all_args, index);
  else
    sizeExp := Expression.SIZE(multaryExp, SOME(Expression.INTEGER(index)));
  end if;
end simplifySizeMultary;

function simplifySizeOfAny
  "Returns the size of dimension index of the first of the given expressions
   whose size can be found without evaluating an expression. The expressions
   are operands of an element-wise operation, so they have the same size."
  input list<Expression> exps;
  input Integer index;
  output Expression sizeExp;
protected
  Expression size_exp;
algorithm
  sizeExp := simplifySizeDim(listHead(exps), index);

  for e in listRest(exps) loop
    if not Expression.contains(sizeExp, isEvaluatingSizeExp) then
      return;
    end if;

    size_exp := simplifySizeDim(e, index);

    if not Expression.contains(size_exp, isEvaluatingSizeExp) then
      sizeExp := size_exp;
    end if;
  end for;
end simplifySizeOfAny;

function isEvaluatingSizeExp
  input Expression exp;
  output Boolean res;
algorithm
  res := match exp
    case Expression.SIZE(exp = Expression.CREF()) then false;
    case Expression.SIZE() then true;
    else false;
  end match;
end isEvaluatingSizeExp;

function simplifyMultary
  input output Expression exp;
algorithm
  exp := match exp
    local
      Operator operator;
      list<Expression> arguments, inv_arguments, const_args, inv_const_args;
      Expression new_const, tmp, result;
      Operator.MathClassification mcl;
      Boolean neutralConst, isNegative;

    // empty multary with addition -> 0
    case Expression.MULTARY(arguments = {}, inv_arguments = {}, operator = operator)
      guard(Operator.isDashClassification(Operator.getMathClassification(operator)))
    then Expression.makeZero(operator.ty);

    // empty multary with multiplication -> 1
    case Expression.MULTARY(arguments = {}, inv_arguments = {}, operator = operator)
    then Expression.makeOne(operator.ty);

    // multary with only one argument
    case Expression.MULTARY(arguments = {tmp}, inv_arguments = {}) algorithm
    then simplify(tmp);

    // non-empty multaries
    case Expression.MULTARY(arguments = arguments, inv_arguments = inv_arguments, operator = operator) algorithm
      // get math classification
      mcl := Operator.getMathClassification(operator);

      // simplify arguments first
      arguments := list(simplify(arg) for arg in arguments);
      inv_arguments := list(simplify(arg) for arg in inv_arguments);
      (arguments, inv_arguments, isNegative) := simplifyMultarySigns(arguments, inv_arguments, mcl);

      // split them into constant and non constant arguments
      (const_args, arguments) := List.splitOnTrue(arguments, isEvaluableLiteral);
      (inv_const_args, inv_arguments) := List.splitOnTrue(inv_arguments, isEvaluableLiteral);

      // combine the constants
      if mcl == NFOperator.MathClassification.ADDITION then
        (new_const, neutralConst) := Ceval.evalMultaryAddSub(const_args, inv_const_args, Operator.typeOf(operator));
      elseif mcl == NFOperator.MathClassification.MULTIPLICATION then
        (new_const, neutralConst) := Ceval.evalMultaryMulDiv(const_args, inv_const_args, Operator.typeOf(operator));
      else
        Error.terminate(getInstanceName() + " detected non-commutative operator in MULTARY(): [" + Operator.mathSymbol(mcl) +
          "]\n with following arguments: " + stringDelimitList(list(Expression.toString(e) for e in const_args), ", ") +
          "\n and following inverse arguments: " + stringDelimitList(list(Expression.toString(e) for e in inv_const_args), ", "),
          sourceInfo());
        fail();
      end if;

      // remove expressions that are in both arguments and inv_arguments
      (arguments, inv_arguments) := cancelTermsInMultary(arguments, inv_arguments);

      // a neutral constant can not be removed if it is the only source of the dimensions, e.g. s * {1.0}
      if neutralConst and not listEmpty(arguments) and Type.dimensionCount(Expression.typeOf(new_const)) >
          List.fold(listAppend(arguments, inv_arguments), maxDimensionCount, 0) then
        neutralConst := false;
      end if;

      result := match (mcl, arguments, inv_arguments)
        // const + {} - {} = const
        case (NFOperator.MathClassification.ADDITION, {}, {})
        then if Expression.isEmpty(new_const) then Expression.makeZero(Expression.typeOf(new_const)) else new_const;

        // const * {} / {} = const
        case (NFOperator.MathClassification.MULTIPLICATION, {}, {})
        then if Expression.isEmpty(new_const) then Expression.makeOne(Expression.typeOf(new_const)) else new_const;

        // 0 + {cr} - {} = cr
        // 1 * {cr} / {} = cr
        case (_, {tmp}, {}) guard(neutralConst) then tmp;

        // 0 + {} - {cr} = - cr
        case (NFOperator.MathClassification.ADDITION, {}, {tmp}) guard(neutralConst)
        then Expression.negate(tmp);

        // 0 * {...} / {...} = 0
        case (NFOperator.MathClassification.MULTIPLICATION, _, _) guard(Expression.isZero(new_const) and not Type.isArray(Operator.typeOf(operator))) then new_const;
        case (NFOperator.MathClassification.MULTIPLICATION, _, _) guard(Expression.isZero(new_const) and Type.hasKnownSize(Operator.typeOf(operator)))
        then Expression.makeZero(Operator.typeOf(operator));

        else Expression.MULTARY(
            arguments     = if neutralConst then arguments else new_const :: arguments,
            inv_arguments = inv_arguments,
            operator      = operator
          );
      end match;

      // negate the expression if there was an odd number of negative arguments (only multiplication)
    then if isNegative then Expression.negate(result) else result;

    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for expression: " + Expression.toString(exp)});
    then fail();
  end match;
end simplifyMultary;

function simplifyMultarySigns
  input list<Expression> arguments;
  input list<Expression> inv_arguments;
  input Operator.MathClassification mcl;
  output list<Expression> new_arguments = {};
  output list<Expression> new_inv_arguments = {};
  output Boolean isNegative = false; // only relevant for multiplication
algorithm
  () := match mcl
    case NFOperator.MathClassification.ADDITION algorithm
      // check if arguments are negative
      // negate them and swap them to the other list
      for arg in listReverse(arguments) loop
        if Expression.isNegated(arg) then
          new_inv_arguments := Expression.negate(arg) :: new_inv_arguments;
        else
          new_arguments := arg :: new_arguments;
        end if;
      end for;
      for arg in listReverse(inv_arguments) loop
        if Expression.isNegated(arg) then
          new_arguments := Expression.negate(arg) :: new_arguments;
        else
          new_inv_arguments := arg :: new_inv_arguments;
        end if;
      end for;
    then ();

    case NFOperator.MathClassification.MULTIPLICATION algorithm
      // check if arguments are negative and negate them.
      // track if there is an even or odd number of negative arguments
      for arg in listReverse(arguments) loop
        if Expression.isNegated(arg) then
          new_arguments := Expression.negate(arg) :: new_arguments;
          isNegative := not isNegative;
        else
          new_arguments := arg :: new_arguments;
        end if;
      end for;
      for arg in listReverse(inv_arguments) loop
        if Expression.isNegated(arg) then
          new_inv_arguments := Expression.negate(arg) :: new_inv_arguments;
          isNegative := not isNegative;
        else
          new_inv_arguments := arg :: new_inv_arguments;
        end if;
      end for;
    then ();

    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
    then fail();
  end match;
end simplifyMultarySigns;

function simplifyBinary
  input output Expression binaryExp;
protected
  Expression e1, e2, se1, se2;
  Operator op;
  list<tuple<InstNode, Expression>> lets;
algorithm
  Expression.BINARY(e1, op, e2) := binaryExp;
  (se1, lets) := liftLets(simplify(e1), {});
  (se2, lets) := liftLets(simplify(e2), lets);

  binaryExp := simplifyBinaryOp(se1, op, se2);

  if Flags.isSet(Flags.NF_EXPAND_OPERATIONS) and not Expression.hasArrayCall(binaryExp) then
    binaryExp := ExpandExp.expand(binaryExp);
  end if;

  binaryExp := wrapLets(binaryExp, lets);
end simplifyBinary;

function simplifyBinaryOp
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;

  import NFOperator.Op;
algorithm
  if Expression.isLiteral(exp1) and Expression.isLiteral(exp2) then
    outExp := Ceval.evalBinaryOp(ExpandExp.expand(exp1), op, ExpandExp.expand(exp2));
  elseif Expression.isArray(exp1) and Expression.isArray(exp2) then
    outExp := match op.op
      case Op.ADD then simplifyBinaryEW(exp1, op, exp2);
      case Op.SUB then simplifyBinaryEW(exp1, op, exp2);
      case Op.ADD_EW then simplifyBinaryEW(exp1, op, exp2);
      case Op.SUB_EW then simplifyBinaryEW(exp1, op, exp2);
      case Op.MUL_EW then simplifyBinaryEW(exp1, op, exp2);
      case Op.DIV_EW then simplifyBinaryEW(exp1, op, exp2);
      case Op.POW_EW then simplifyBinaryEW(exp1, op, exp2);
      else Expression.BINARY(exp1, op, exp2);
    end match;
  else
    outExp := match op.op
      case Op.ADD then simplifyBinaryAdd(exp1, op, exp2);
      case Op.SUB then simplifyBinarySub(exp1, op, exp2);
      case Op.MUL then simplifyBinaryMul(exp1, op, exp2);
      case Op.DIV then simplifyBinaryDiv(exp1, op, exp2);
      case Op.POW then simplifyBinaryPow(exp1, op, exp2);
      case Op.POW_SCALAR_ARRAY then simplifyBinaryPow(exp1, op, exp2);
      case Op.POW_ARRAY_SCALAR then simplifyBinaryPow(exp1, op, exp2);
      case Op.SCALAR_PRODUCT then simplifyScalarProduct(exp1, op, exp2);
      else Expression.BINARY(exp1, op, exp2);
    end match;
  end if;
end simplifyBinaryOp;

function simplifyBinaryAdd
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;

  import NFOperator.Op;
protected
  Expression c, e;
algorithm
  if Expression.isZero(exp1) then
    // 0 + e = e
    outExp := exp2;
  elseif Expression.isZero(exp2) then
    // e + 0 = e
    outExp := exp1;
  elseif Expression.isNegated(exp1) then
    if Expression.isNegated(exp2) then
      // (-e1) + (-e2) = -(e1 + e2)
      outExp := Expression.negate(Expression.BINARY(Expression.negate(exp1), op, Expression.negate(exp2)));
    else
      // (-e1) + e2 = e2 - e1
      outExp := simplifyBinarySub(exp2, Operator.invert(op), Expression.negate(exp1));
    end if;
  elseif Expression.isNegated(exp2) then
    // e1 + (-e2) = e1 - e2
    outExp := simplifyBinarySub(exp1, Operator.invert(op), Expression.negate(exp2));
  else
    outExp := match exp1
      // (e - c1) + c2 = e + (c2 - c1)
      case Expression.BINARY(exp1 = e, operator = Operator.OPERATOR(op = Op.SUB), exp2 = c)
        guard Expression.isLiteral(c) and Expression.isLiteral(exp2)
        then simplifyBinaryAdd(e, op, Ceval.evalBinaryOp(exp2, Operator.invert(op), c));
      else Expression.BINARY(exp1, op, exp2);
    end match;
  end if;
end simplifyBinaryAdd;

function simplifyBinarySub
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;

  import NFOperator.Op;
protected
  Expression c, e;
algorithm
  if Expression.isZero(exp1) then
    // 0 - e = -e
    outExp := Expression.negate(exp2);
  elseif Expression.isZero(exp2) then
    // e - 0 = e
    outExp := exp1;
  elseif Expression.isEqual(exp1, exp2) then
    // e - e = 0
    outExp := Expression.makeZero(Operator.typeOf(op));
  elseif Expression.isNegated(exp1) then
    if Expression.isNegated(exp2) then
      // (-e1) - (-e2) = e2 - e1
      outExp := Expression.BINARY(Expression.negate(exp2), op, Expression.negate(exp1));
    else
      // (-e1) - e2 = -(e1 + e2)
      outExp := Expression.negate(simplifyBinaryAdd(Expression.negate(exp1), Operator.invert(op), exp2));
    end if;
  elseif Expression.isNegated(exp2) then
    // e1 - (-e2) = e1 + e2
    outExp := simplifyBinaryAdd(exp1, Operator.invert(op), Expression.negate(exp2));
  else
    outExp := match (exp1, exp2)
      // (e + c1) - c2 = e + (c1 - c2)
      case (Expression.BINARY(exp1 = e, operator = Operator.OPERATOR(op = Op.ADD), exp2 = c), _)
        guard Expression.isLiteral(c) and Expression.isLiteral(exp2)
        then simplifyBinaryAdd(e, Operator.invert(op), simplifyBinaryOp(c, op, exp2));
      // c1 - (c2 - e) = (c1 - c2) + e
      case (_, Expression.BINARY(exp1 = c, operator = Operator.OPERATOR(op = Op.SUB), exp2 = e))
        guard Expression.isLiteral(exp1) and Expression.isLiteral(c)
        then simplifyBinaryAdd(simplifyBinaryOp(exp1, op, c), Operator.invert(op), e);
      else Expression.BINARY(exp1, op, exp2);
    end match;
  end if;
end simplifyBinarySub;

function simplifyBinaryMul
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  input Boolean switched = false;
  output Expression outExp;
algorithm
  outExp := match exp1
    // 0 * e = 0, the zero has to keep the dimensions if e is an array
    case Expression.INTEGER(value = 0) guard(not Type.isArray(Operator.typeOf(op))) then exp1;
    case Expression.REAL(value = 0.0) guard(not Type.isArray(Operator.typeOf(op))) then exp1;
    case Expression.INTEGER(value = 0) guard(Type.hasKnownSize(Operator.typeOf(op))) then Expression.makeZero(Operator.typeOf(op));
    case Expression.REAL(value = 0.0) guard(Type.hasKnownSize(Operator.typeOf(op))) then Expression.makeZero(Operator.typeOf(op));

    // 1 * e = e
    case Expression.INTEGER(value = 1) then exp2;
    case Expression.REAL(value = 1.0) then exp2;

    else
      if switched then
        Expression.BINARY(exp2, op, exp1)
      else
        simplifyBinaryMul(exp2, op, exp1, true);
  end match;
end simplifyBinaryMul;

function simplifyBinaryDiv
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;
algorithm
  // fix constants
  // e / 1 = e
  // e / (-1) = -e
  // 0 / e = 0 (e <> 0)
  outExp :=
    if Expression.isOne(exp2) then exp1
    elseif Expression.isMinusOne(exp2) then Expression.negate(exp1)
    elseif Expression.isZero(exp1) and Expression.isNonZero(exp2) then exp1
    // fix minus signs
    // (-e1)/(-e2) = e1/e2
    // e1/(-e2) = -(e1/e2)
    // (-e1)/e2 = -(e1/e2)
    // e1/e2 = e1/e2
    else match (Expression.isNegated(exp1), Expression.isNegated(exp1))
      case (true, true)   then Expression.BINARY(Expression.negate(exp1), op, Expression.negate(exp2));
      case (false, true)  then Expression.negate(Expression.BINARY(exp1, op, Expression.negate(exp2)));
      case (true, false)  then Expression.negate(Expression.BINARY(Expression.negate(exp1), op, exp2));
      case (false, false) then Expression.BINARY(exp1, op, exp2);
    end match;
end simplifyBinaryDiv;

function simplifyBinaryPow
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;
algorithm
  if Expression.isZero(exp2) then
    outExp := Expression.makeOne(Operator.typeOf(op));
  elseif Expression.isOne(exp2) then
    outExp := exp1; // FIXME cast to type of `op`
  elseif Expression.isZero(exp1) and Expression.isPositive(exp2) then
    outExp := Expression.makeZero(Operator.typeOf(op));
  elseif Expression.isOne(exp1) then
    outExp := Expression.makeOne(Operator.typeOf(op));
  else
    outExp := Expression.BINARY(exp1, op, exp2);
  end if;
end simplifyBinaryPow;

function simplifyScalarProduct
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;
algorithm
  if Type.isEmptyArray(Expression.typeOf(exp1)) then
    outExp := Expression.makeZero(op.ty);
    return;
  end if;

  outExp := match (exp1, exp2)
    // {0, x, y} * {z, 0, 0} = 0
    case (Expression.ARRAY(), Expression.ARRAY())
      guard arrayLength(exp1.elements) == arrayLength(exp2.elements)
      algorithm
        for i in 1:arrayLength(exp1.elements) loop
          if not (Expression.isZero(arrayGetNoBoundsChecking(exp1.elements, i)) or
                  Expression.isZero(arrayGetNoBoundsChecking(exp2.elements, i))) then
            outExp := Expression.BINARY(exp1, op, exp2);
            return;
          end if;
        end for;
      then
        Expression.makeZero(op.ty);

    // {0, 0, 0} * x = 0 and x * {0, 0, 0} = 0
    case (_, _)
      guard Expression.isZero(exp1) or Expression.isZero(exp2)
      then Expression.makeZero(op.ty);

    else Expression.BINARY(exp1, op, exp2);
  end match;
end simplifyScalarProduct;

function simplifyBinaryEW
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression outExp;
algorithm
  outExp := Expression.makeArray(Operator.typeOf(op),
    Array.threadMap(Expression.arrayElements(exp1), Expression.arrayElements(exp2),
                    function simplifyBinaryOp(op = Operator.stripEW(Operator.unlift(op)))));
end simplifyBinaryEW;

function simplifyUnary
  input output Expression unaryExp;
protected
  Expression e, se;
  Operator op;
  list<tuple<InstNode, Expression>> lets = {};
algorithm
  unaryExp := match unaryExp
    case Expression.UNARY(_, Expression.UNARY(_, e))
    then simplify(e);

    case Expression.UNARY(op, e) algorithm
      (se, lets) := liftLets(simplify(e), lets);
    then simplifyUnaryOp(se, op);

    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
    then fail();
  end match;

  if Flags.isSet(Flags.NF_EXPAND_OPERATIONS) and not Expression.hasArrayCall(unaryExp) then
    unaryExp := ExpandExp.expand(unaryExp);
  end if;

  unaryExp := wrapLets(unaryExp, lets);
end simplifyUnary;

function simplifyUnaryOp
  input Expression exp;
  input Operator op;
  output Expression outExp;
algorithm
  if Expression.isLiteral(exp) then
    outExp := Ceval.evalUnaryOp(exp, op);
  else
    outExp := simplifyUnarySign(exp, true);
  end if;
end simplifyUnaryOp;

function simplifyUnarySign
  input output Expression unaryExp;
  input Boolean isNegative = false;
algorithm
  unaryExp := match unaryExp
    case Expression.UNARY() then simplifyUnarySign(unaryExp.exp, not isNegative);
    else if isNegative then Expression.negate(unaryExp) else unaryExp;
  end match;
end simplifyUnarySign;

function simplifyLogicBinary
  input output Expression binaryExp;
protected
  Expression e1, e2, se1, se2;
  Operator op;
algorithm
  Expression.LBINARY(e1, op, e2) := binaryExp;
  se1 := simplify(e1);
  se2 := simplify(e2);

  binaryExp := match op.op
    case Op.AND then simplifyLogicBinaryAnd(se1, op, se2);
    case Op.OR then simplifyLogicBinaryOr(se1, op, se2);
  end match;
end simplifyLogicBinary;

function simplifyLogicBinaryAnd
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression exp;
algorithm
  exp := match (exp1, exp2)
    local
      Operator o;
      array<Expression> arr;

    // false and e => false
    case (Expression.BOOLEAN(false), _) then exp1;
    // e and false => false
    case (_, Expression.BOOLEAN(false)) then exp2;
    // true and e => e
    case (Expression.BOOLEAN(true), _)  then exp2;
    // e and true => e
    case (_, Expression.BOOLEAN(true))  then exp1;

    case (Expression.ARRAY(), Expression.ARRAY())
      algorithm
        o := Operator.unlift(op);
        arr := Array.threadMap(exp1.elements, exp2.elements,
          function simplifyLogicBinaryAnd(op = o));
      then
        Expression.makeArray(Operator.typeOf(op), arr);

    else Expression.LBINARY(exp1, op, exp2);
  end match;
end simplifyLogicBinaryAnd;

function simplifyLogicBinaryOr
  input Expression exp1;
  input Operator op;
  input Expression exp2;
  output Expression exp;
algorithm
  exp := match (exp1, exp2)
    local
      Operator o;
      array<Expression> arr;

    // true or e => true
    case (Expression.BOOLEAN(true), _) then exp1;
    // e or true => true
    case (_, Expression.BOOLEAN(true)) then exp2;
    // false or e => e
    case (Expression.BOOLEAN(false), _) then exp2;
    // e or false => e
    case (_, Expression.BOOLEAN(false)) then exp1;

    case (Expression.ARRAY(), Expression.ARRAY())
      algorithm
        o := Operator.unlift(op);
        arr := Array.threadMap(exp1.elements, exp2.elements,
          function simplifyLogicBinaryOr(op = o));
      then
        Expression.makeArray(Operator.typeOf(op), arr);

    else Expression.LBINARY(exp1, op, exp2);
  end match;
end simplifyLogicBinaryOr;

function simplifyLogicUnary
  input output Expression unaryExp;
protected
  Expression e, se, newExp;
  Operator op;
algorithm
  unaryExp := match unaryExp
    case Expression.LUNARY(_, Expression.LUNARY(_, e))
    then simplify(e);

    case Expression.LUNARY(op, e) algorithm
      se := simplify(e);

      if Expression.isLiteral(se) then
        newExp := Ceval.evalLogicUnaryOp(se, op);
      elseif not referenceEq(e, se) then
        newExp := Expression.LUNARY(op, se);
      else
        newExp := unaryExp;
      end if;
    then newExp;
  end match;
end simplifyLogicUnary;

function simplifyRelation
  input output Expression relationExp;
protected
  Expression e1, e2, se1, se2;
  Operator op;
  Integer index;
algorithm
  Expression.RELATION(e1, op, e2, index) := relationExp;
  se1 := simplify(e1);
  se2 := simplify(e2);

  if Expression.isLiteral(se1) and Expression.isLiteral(se2) then
    relationExp := Ceval.evalRelationOp(se1, op, se2);
  elseif not (referenceEq(e1, se1) and referenceEq(e2, se2)) then
    relationExp := Expression.RELATION(se1, op, se2, index);
  end if;
end simplifyRelation;

function simplifyIf
  input output Expression ifExp;
protected
  Type ty;
  Expression cond, tb, fb;
  Boolean tb_val;
algorithm
  Expression.IF(ty, cond, tb, fb) := ifExp;
  cond := simplify(cond);

  ifExp := match cond
    case Expression.BOOLEAN()
      then simplify(if cond.value then tb else fb);

    else
      algorithm
        tb := simplify(tb);
        fb := simplify(fb);

        if Expression.isEqual(tb, fb) then
          // if cond then x else x => x
          ifExp := tb;
        elseif Expression.isBoolean(tb) and Expression.isBoolean(fb) then
          // if cond then true else false => cond
          // if cond then false else true => not cond
          Expression.BOOLEAN(value = tb_val) := tb;
          ifExp := if tb_val then cond else Expression.logicNegate(cond);
        else
          ty := if Type.isConditionalArray(ty) then
            Type.setConditionalArrayTypes(ty, Expression.typeOf(tb), Expression.typeOf(fb)) else
            Expression.typeOf(tb);
          ifExp := Expression.IF(ty, cond, tb, fb);
        end if;
      then
        ifExp;

  end match;
end simplifyIf;

function isEvaluableLiteral
  "literals that can be combined by constant evaluation, records need their operator functions"
  input Expression exp;
  output Boolean b = Expression.isLiteral(exp) and not Type.isComplex(Type.arrayElementType(Expression.typeOf(exp)));
end isEvaluableLiteral;

function maxDimensionCount
  input Expression exp;
  input output Integer count;
algorithm
  count := max(count, Type.dimensionCount(Expression.typeOf(exp)));
end maxDimensionCount;

function simplifySubscriptedExp
  input output Expression subscriptedExp;
protected
  Expression e;
  list<Subscript> subs;
  Type ty;
  Boolean split;
algorithm
  Expression.SUBSCRIPTED_EXP(e, subs, ty, split) := subscriptedExp;
  subscriptedExp := simplify(e);
  subs := Subscript.simplifyList(subs, Type.arrayDims(Expression.typeOf(e)));

  if not split and not List.all(subs, Subscript.isLiteral) and Type.isScalar(ty) then
    // Select the first element as long as the subscripted expression is an
    // array where all elements are equal, unless all the subscripts are literal
    // in which case it's cheaper to just apply them.
    while not listEmpty(subs) and Expression.isArray(subscriptedExp) and not Expression.isEmptyArray(subscriptedExp) and
          Array.allEqual(Expression.arrayElements(subscriptedExp), Expression.isEqual) loop
      subs := listRest(subs);
      subscriptedExp := arrayGet(Expression.arrayElements(subscriptedExp), 1);
    end while;

    if listEmpty(subs) then
      return;
    end if;
  end if;


  if split then
    subscriptedExp := Expression.SUBSCRIPTED_EXP(subscriptedExp, subs, ty, split);
  else
    subscriptedExp := Expression.applySubscripts(subs, subscriptedExp);
  end if;
end simplifySubscriptedExp;

function simplifyTupleElement
  input output Expression tupleExp;
protected
  Expression e;
  Integer index;
algorithm
  Expression.TUPLE_ELEMENT(tupleExp = e, index = index) := tupleExp;
  e := simplify(e);
  tupleExp := Expression.tupleElement(e, index);
end simplifyTupleElement;

function simplifyRecordElement
  input output Expression exp;
protected
  Expression e, e2;
  Integer idx;
  Type ty;
algorithm
  Expression.RECORD_ELEMENT(e, idx, _, ty) := exp;
  e2 := simplify(e);

  if not referenceEq(e, e2) then
    exp := Expression.nthRecordElement(idx, e2);
  end if;
end simplifyRecordElement;

public function combineConstantNumbers
  input list<Expression> const      "has to be a list of REAL(), INTEGER() and/or CAST()";
  input list<Expression> inv_const  "has to be a list of REAL(), INTEGER() and/or CAST()";
  input Operator.MathClassification mcl;
  input Type ty;
  output Expression res;
protected
  Real tmp, result;
algorithm
  res := match mcl

    case NFOperator.MathClassification.ADDITION algorithm
      result := 0.0;
      // sum all constants
      for exp in const loop
        tmp := getConstantValue(exp);
        result := result + tmp;
      end for;
      // subtract all inverse constants
      for exp in inv_const loop
        tmp := getConstantValue(exp);
        result := result - tmp;
      end for;
      res := if Type.isInteger(ty)  then Expression.INTEGER(realInt(result))
                                    else Expression.REAL(result);
    then res;

    case NFOperator.MathClassification.MULTIPLICATION algorithm
      result := 1.0;
      // multiply all constants
      for exp in const loop
        tmp := getConstantValue(exp);
        result := result * tmp;
      end for;
      if result == 0.0 then
        // numerator is zero
        if List.any(inv_const, Expression.isZero) then
          res := Expression.makeNaN(ty);
        else
          res := Expression.makeZero(ty);
        end if;
      else
        // divide all inverse constants
        for exp in inv_const loop
          tmp := getConstantValue(exp);
          result := result / tmp;
        end for;
        res := if Type.isInteger(ty)  then Expression.INTEGER(realInt(result))
                                      else Expression.REAL(result);
      end if;
    then res;

    else algorithm
      Error.terminate(getInstanceName() + " detected non-commutative operator in MULTARY(): [" + Operator.mathSymbol(mcl) +
       "]\n with following arguments: " + stringDelimitList(list(Expression.toString(e) for e in const), ", ") +
       "\n and following inverse arguments: " + stringDelimitList(list(Expression.toString(e) for e in inv_const), ", "),
       sourceInfo());
    then fail();

  end match;
end combineConstantNumbers;

protected function getConstantValue
  input Expression exp;
  output Real value;
algorithm
  try
    value := Expression.realValue(Ceval.evalExp(exp));
  else
    Error.addInternalError(getInstanceName() + " expression is not known to be a constant number: " + Expression.toString(exp), sourceInfo());
    fail();
  end try;
end getConstantValue;

function cancelTermsInMultary
  input list<Expression> inArguments;
  input list<Expression> inInv_arguments;
  output list<Expression> outArguments = {};
  output list<Expression> outInv_arguments = {};
protected
  UnorderedMap<Expression, Integer> counter;
  Expression arg;
  Integer count;

  function inc
    input Option<Integer> oldValue;
    input Integer step;
    output Integer value;
  algorithm
    value := match oldValue
      case SOME(value) then value + step;
      else step;
    end match;
  end inc;
algorithm
  if listEmpty(inArguments) or listEmpty(inInv_arguments) then
    // nothing can cancel
    outArguments := inArguments;
    outInv_arguments := inInv_arguments;
    return;
  end if;

  // count occurences of expressions (numerator +1, denominator -1)
  counter := UnorderedMap.new<Integer>(Expression.hash, Expression.isEqual);
  for arg in inArguments loop
    UnorderedMap.addUpdate(arg, function inc(step = 1), counter);
  end for;
  for arg in inInv_arguments loop
    UnorderedMap.addUpdate(arg, function inc(step = -1), counter);
  end for;

  // reconstruct numerator and denominator with remaining terms
  for tpl in UnorderedMap.toList(counter) loop
    (arg, count) := tpl;
    if count > 0 then
      for i in 1:count loop
        outArguments := arg :: outArguments;
      end for;
    elseif count < 0 then
      for i in 1:-count loop
        outInv_arguments := arg :: outInv_arguments;
      end for;
    end if;
  end for;
  outArguments      := listReverseInPlace(outArguments);
  outInv_arguments  := listReverseInPlace(outInv_arguments);
end cancelTermsInMultary;

public function combineBinaries
  "just a wrapper to remove the interface for traversal"
  input output Expression exp;
algorithm
  exp := Expression.map(exp, removeTrivialScalarProduct);
  exp := combineBinariesExp(exp);
end combineBinaries;

public function splitMultary
  "inverse functionality to combineBinaries.
  returns a multary to its binary representation, as a balanced tree."
  input output Expression exp;
algorithm
  exp := match exp
    local
      Expression new_exp, rhs;
      list<Expression> args, inv_args;
      Operator inv_op;
      Boolean is_add;

    case Expression.MULTARY() algorithm
      args := exp.arguments;
      inv_args := exp.inv_arguments;
      inv_op := Operator.invert(exp.operator);
      is_add := Operator.getMathClassification(exp.operator) == NFOperator.MathClassification.ADDITION;

      if listEmpty(args) then
        if listEmpty(inv_args) then
          new_exp := if is_add then Expression.makeZero(Operator.typeOf(exp.operator))
                               else Expression.makeOne(Operator.typeOf(exp.operator));
        elseif is_add then
          // -a - b becomes -(a + b)
          new_exp := Expression.negate(chainBinaries(inv_args, exp.operator));
          inv_args := {};
        else
          // create an artificial scalar 1 to divide by the inverse arguments
          new_exp := Expression.makeOne(Type.arrayElementType(Operator.typeOf(exp.operator)));
        end if;
      else
        new_exp := chainBinaries(args, exp.operator);
      end if;

      if listLength(inv_args) > MAX_CHAIN_TERMS then
        // a - b - c becomes a - (b + c): one level, not one per term
        rhs := chainBinaries(inv_args, exp.operator);
        new_exp := Expression.BINARY(new_exp,
          Operator.repairBinary(inv_op, Expression.typeOf(new_exp), Expression.typeOf(rhs)), rhs);
      else
        for arg in inv_args loop
          new_exp := Expression.BINARY(new_exp,
            Operator.repairBinary(inv_op, Expression.typeOf(new_exp), Expression.typeOf(arg)), arg);
        end for;
      end if;
    then new_exp;

    else exp;
  end match;
end splitMultary;

public function chainBinaries
  "Chains the expressions with the given operator. A chain of more than
  MAX_CHAIN_TERMS is instead paired up level by level, keeping their order, so
  that the result is log2(N) deep instead of N."
  input list<Expression> args;
  input Operator op;
  output Expression exp;
protected
  list<Expression> level = args, next;
  Expression e1, e2;
  Operator fixed_op;
algorithm
  if listLength(args) <= MAX_CHAIN_TERMS then
    exp :: level := args;

    for e in level loop
      exp := Expression.BINARY(exp,
        Operator.repairBinary(op, Expression.typeOf(exp), Expression.typeOf(e)), e);
    end for;

    return;
  end if;

  while not listEmpty(level) and not listEmpty(listRest(level)) loop
    next := {};
    while not listEmpty(level) loop
      e1 :: level := level;
      if listEmpty(level) then
        next := e1 :: next;
      else
        e2 :: level := level;
        fixed_op := Operator.repairBinary(op, Expression.typeOf(e1), Expression.typeOf(e2));
        next := Expression.BINARY(e1, fixed_op, e2) :: next;
      end if;
    end while;
    level := listReverseInPlace(next);
  end while;
  exp := listHead(level);
end chainBinaries;

protected function combineBinariesExp
  "author: kabdelhak 09-2020
  Combines binaries for better handling in the backend.
  NOTE: 1. does not do any other simplification
        2. also combines inverse operations
  e.g. BINARY(BINARY(2, /, y^2), *, BINARY(3, *, x))
   --> MULTARY({2, 3, x}, {y^2},*)"
  input Expression exp;
  input Option<Operator> optOperator = NONE();
  input output Expression result = Expression.EMPTY(Expression.typeOf(exp));
  input Boolean inverse = false;
algorithm
  result := match (optOperator, exp)
    local
      Operator op;
      Expression new_exp;
      ComponentRef cref;
      Call call;

    // #######################################################
    //          Building MULTARY() recursively
    // #######################################################

    // case 1.0 binary SOME(op) same operator (+, *)
    case (SOME(op), Expression.BINARY()) guard(Operator.compare(op, exp.operator) == 0) algorithm
      result := combineBinariesExp(exp.exp1, SOME(op), result, inverse);
      result := combineBinariesExp(exp.exp2, SOME(op), result, inverse);
    then result;

    // case 1.1 multary SOME(op) same operator (+, *)
    case (SOME(op), Expression.MULTARY()) guard(Operator.compare(op, exp.operator) == 0) algorithm
      for arg in exp.arguments loop
        result := combineBinariesExp(arg, SOME(exp.operator), result, inverse);
      end for;
      for arg in exp.inv_arguments loop
        result := combineBinariesExp(arg, SOME(exp.operator), result, not inverse);
      end for;
    then result;

    // case 2.0 binary SOME(op) inverse operator (-, :)
    case (SOME(op), Expression.BINARY()) guard(Operator.isCombineable(op, exp.operator)) algorithm
      result := combineBinariesExp(exp.exp1, SOME(op), result, inverse);
      result := combineBinariesExp(exp.exp2, SOME(op), result, not inverse);
    then result;

    // case 2.1 multary SOME(op) inverse operator (-, :)
    case (SOME(op), Expression.MULTARY()) guard(Operator.isCombineable(op, exp.operator)) algorithm
      for arg in exp.arguments loop
        result := combineBinariesExp(arg, SOME(exp.operator), result, inverse);
      end for;
      for arg in exp.inv_arguments loop
        result := combineBinariesExp(arg, SOME(exp.operator), result, not inverse);
      end for;
    then result;

    // ##########################################################
    //                 Starts a new MULTARY()
    // previous not compatible or no MULTARY on the stack at all
    // ##########################################################

   // case 3.0 _ binary | commutative operator (+, *)
    case (_, Expression.BINARY()) guard(Operator.isCommutative(exp.operator)) algorithm
      new_exp := Expression.MULTARY({}, {}, exp.operator);
      new_exp := combineBinariesExp(exp.exp2, SOME(exp.operator), new_exp, false);
      new_exp := combineBinariesExp(exp.exp1, SOME(exp.operator), new_exp, false);
    then addArgument(result, new_exp, inverse);

    // case 3.1 _ multary | commutative operator (+, *)
    case (_, Expression.MULTARY()) guard(Operator.isCommutative(exp.operator)) algorithm
      new_exp := Expression.MULTARY({}, {}, exp.operator);
      for arg in exp.arguments loop
        new_exp := combineBinariesExp(arg, SOME(exp.operator), new_exp, false);
      end for;
      for arg in exp.inv_arguments loop
        new_exp := combineBinariesExp(arg, SOME(exp.operator), new_exp, true);
      end for;
    then addArgument(result, new_exp, inverse);

    // case 4.0 _ binary | soft commutative operator (-, :)
    case (_, Expression.BINARY()) guard(Operator.isSoftCommutative(exp.operator)) algorithm
      op := Operator.invert(exp.operator);
      new_exp := Expression.MULTARY({}, {}, op);
      new_exp := combineBinariesExp(exp.exp1, SOME(op), new_exp, false);
      new_exp := combineBinariesExp(exp.exp2, SOME(op), new_exp, true);
    then addArgument(result, new_exp, inverse);

    // case 4.1 _ multary soft | commutative operator (-, :)
    // THIS IS NOT ALLOWED TO EXIST!

    // #######################################################
    //      Other expressions that do not get combined
    // #######################################################

    // going deeper on the different expression types

    case (_, Expression.CREF(cref = cref as ComponentRef.CREF())) algorithm
      cref.subscripts := list(combineBinariesSubscript(sub) for sub in cref.subscripts);
      exp.cref := cref;
    then addArgument(result, exp, inverse);

    case (_, Expression.ARRAY()) algorithm
      if not exp.literal then
        exp.elements := Array.map(exp.elements,
          function combineBinariesExp(optOperator = NONE(),
            result = Expression.EMPTY(Expression.typeOf(exp)), inverse = false));
      end if;
    then addArgument(result, exp, inverse);

    case (_, Expression.RANGE()) algorithm
      exp.start := combineBinariesExp(exp.start);
      exp.stop := combineBinariesExp(exp.stop);
      if isSome(exp.step) then
        exp.step := SOME(combineBinariesExp(Util.getOption(exp.step)));
      end if;
    then addArgument(result, exp, inverse);

    case (_, Expression.TUPLE()) algorithm
      exp.elements := list(combineBinariesExp(element) for element in exp.elements);
    then addArgument(result, exp, inverse);

    case (_, Expression.RECORD()) algorithm
      exp.elements := list(combineBinariesExp(element) for element in exp.elements);
    then addArgument(result, exp, inverse);

    case (_, Expression.CALL(call = call as Call.TYPED_CALL())) algorithm
      call.arguments := list(combineBinariesExp(arg) for arg in call.arguments);
      exp.call := call;
    then addArgument(result, exp, inverse);

    case (_, Expression.SIZE()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
      if isSome(exp.dimIndex) then
        exp.dimIndex := SOME(combineBinariesExp(Util.getOption(exp.dimIndex)));
      end if;
    then addArgument(result, exp, inverse);

    case (_, Expression.UNARY()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
    then addArgument(result, exp, inverse);

    // ToDo: rules for logical operators (LMULTARY ?)
    // For now leave them as is and traverse branches
    case (_, Expression.LBINARY()) algorithm
      exp.exp1 := combineBinariesExp(exp.exp1);
      exp.exp2 := combineBinariesExp(exp.exp2);
    then addArgument(result, exp, inverse);

    case (_, Expression.LUNARY()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
    then addArgument(result, exp, inverse);

    case (_, Expression.RELATION()) algorithm
      exp.exp1 := combineBinariesExp(exp.exp1);
      exp.exp2 := combineBinariesExp(exp.exp2);
    then addArgument(result, exp, inverse);

    case (_, Expression.IF()) algorithm
      exp.condition := combineBinariesExp(exp.condition);
      exp.trueBranch := combineBinariesExp(exp.trueBranch);
      exp.falseBranch := combineBinariesExp(exp.falseBranch);
    then addArgument(result, exp, inverse);

    case (_, Expression.CAST()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
    then addArgument(result, exp, inverse);

    case (_, Expression.BOX()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
    then addArgument(result, exp, inverse);

    case (_, Expression.UNBOX()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
    then addArgument(result, exp, inverse);

    case (_, Expression.SUBSCRIPTED_EXP()) algorithm
      exp.exp := combineBinariesExp(exp.exp);
      exp.subscripts := list(combineBinariesSubscript(sub) for sub in exp.subscripts);
    then addArgument(result, exp, inverse);

    case (_, Expression.TUPLE_ELEMENT()) algorithm
      exp.tupleExp := combineBinariesExp(exp.tupleExp);
    then addArgument(result, exp, inverse);

    case (_, Expression.RECORD_ELEMENT()) algorithm
      exp.recordExp := combineBinariesExp(exp.recordExp);
    then addArgument(result, exp, inverse);

    case (_, Expression.MUTABLE()) algorithm
      Mutable.update(exp.exp, combineBinariesExp(Mutable.access(exp.exp)));
    then addArgument(result, exp, inverse);

    case (_, Expression.PARTIAL_FUNCTION_APPLICATION()) algorithm
      exp.args := list(combineBinariesExp(arg) for arg in exp.args);
    then addArgument(result, exp, inverse);

    // done on this branch
    else addArgument(result, exp, inverse);
  end match;
end combineBinariesExp;

protected function combineBinariesSubscript
  input output Subscript subscript;
algorithm
  subscript := match subscript
    case Subscript.UNTYPED() algorithm
      subscript.exp := combineBinariesExp(subscript.exp);
    then subscript;

    case Subscript.INDEX() algorithm
      subscript.index := combineBinariesExp(subscript.index);
    then subscript;

    case Subscript.SLICE() algorithm
      subscript.slice := combineBinariesExp(subscript.slice);
    then subscript;

    case Subscript.EXPANDED_SLICE() algorithm
      subscript.indices := list(combineBinariesSubscript(sub) for sub in subscript.indices);
    then subscript;

    else subscript;
  end match;
end combineBinariesSubscript;

protected function addArgument
  input output Expression exp;
  input Expression arg;
  input Boolean inverse;
algorithm
  exp := match exp
    // add to inverse arguments
    case Expression.MULTARY() guard(inverse) algorithm
      exp.inv_arguments := arg :: exp.inv_arguments;
    then exp;

    // add to arguments
    case Expression.MULTARY() algorithm
      exp.arguments := arg :: exp.arguments;
    then exp;

    // no multary on the stack, just return the expression
    case Expression.EMPTY() then arg;

    // cannot be parsed
    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed to add : " +
        Expression.toString(arg) + " to " + Expression.toString(exp) + ". Only works for MULTARY()!"});
    then fail();
  end match;
end addArgument;

function removeTrivialScalarProduct
  "removes trivial scalar products of size 1 vectors"
  input output Expression exp;
protected
  Type ty;
  Expression exp1, exp2;
  list<Subscript> subs;
algorithm
  exp := match exp
    // only do something for scalar products of size 1 vectors
    case Expression.BINARY(operator = Operator.OPERATOR(ty = ty, op = NFOperator.Op.SCALAR_PRODUCT))
      guard(Type.sizeOf(Expression.typeOf(exp.exp1)) == 1 and Type.sizeOf(Expression.typeOf(exp.exp2)) == 1) algorithm
      // generate "1" subscript for each dimension of the vector and apply them to left and right binary argument
      subs := list(Subscript.INDEX(index = Expression.INTEGER(1)) for d in Type.arrayDims(Expression.typeOf(exp.exp1)));
      exp1 := Expression.applySubscripts(subs, exp.exp1);
      subs := list(Subscript.INDEX(index = Expression.INTEGER(1)) for d in Type.arrayDims(Expression.typeOf(exp.exp2)));
      exp2 := Expression.applySubscripts(subs, exp.exp2);
    then Expression.BINARY(exp1, Operator.OPERATOR(ty, NFOperator.Op.MUL, false), exp2);
    else exp;
  end match;
end removeTrivialScalarProduct;

function simplifyURIToFilename
  input Expression arg;
  input Call call;
  output Expression outExp;
algorithm
  if Flags.getConfigBool(Flags.BUILDING_FMU) then
    outExp := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.FMU_LOAD_RESOURCE, {arg}, Call.variability(call), NFPrefixes.Purity.IMPURE));
  else
    outExp := Expression.CALL(call);
  end if;
end simplifyURIToFilename;

annotation(__OpenModelica_Interface="nf_frontend");
end NFSimplifyExp;

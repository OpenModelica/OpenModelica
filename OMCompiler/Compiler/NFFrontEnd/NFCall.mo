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

encapsulated uniontype NFCall

import Absyn;
import AbsynUtil;
import BaseModelica;
import DAE;
import Expression = NFExpression;
import NFCallAttributes;
import NFInstNode.InstNode;
  import NFInstNode;
import NFPrefixes.{Variability, Purity};
import Type = NFType;
import Record = NFRecord;

protected
import Binding = NFBinding;
import BuiltinCall = NFBuiltinCall;
import Ceval = NFCeval;
import Component = NFComponent;
import ComponentRef = NFComponentRef;
import Dimension = NFDimension;
import ErrorExt;
import EvalFunction = NFEvalFunction;
import Inline = NFInline;
import Inst = NFInst;
import JSON;
import List;
import Lookup = NFLookup;
import MetaModelica.Dangerous.listReverseInPlace;
import Class = NFClass;
import NFFunction.Function;
import NFFunction.FunctionMatchKind;
import NFFunction.MatchedFunction;
import NFFunction.NamedArg;
import NFFunction.TypedArg;
import NFInstNode.CachedData;
import Operator = NFOperator;
import Prefixes = NFPrefixes;
import Restriction = NFRestriction;
import SCodeUtil;
import SimplifyExp = NFSimplifyExp;
import Structural = NFStructural;
import Subscript = NFSubscript;
import TypeCheck = NFTypeCheck;
import Typing = NFTyping;
import Util;
import NFScriptVariables;
import NFScriptVariables.ScriptValue;
import InstContext = NFInstContext;
import System;
import Global;
import ComplexType = NFComplexType;

import Call = NFCall;

protected
  import NFCallParameterTree;
  type ParameterTree = NFCallParameterTree.Tree;
public
  record UNTYPED_CALL
    ComponentRef ref;
    list<Expression> arguments;
    list<NamedArg> named_args;
  end UNTYPED_CALL;

  record ARG_TYPED_CALL
    ComponentRef ref;
    list<TypedArg> positional_args;
    list<TypedArg> named_args;
  end ARG_TYPED_CALL;

  record TYPED_CALL
    Function fn;
    Type ty;
    Variability var;
    Purity purity;
    list<Expression> arguments;
    NFCallAttributes attributes;
  end TYPED_CALL;

  record UNTYPED_ARRAY_CONSTRUCTOR
    Expression exp;
    list<tuple<InstNode, Expression>> iters;
  end UNTYPED_ARRAY_CONSTRUCTOR;

  record TYPED_ARRAY_CONSTRUCTOR
    Type ty;
    Variability var;
    Purity purity;
    Expression exp;
    list<tuple<InstNode, Expression>> iters;
  end TYPED_ARRAY_CONSTRUCTOR;

  record UNTYPED_REDUCTION
    ComponentRef ref;
    Expression exp;
    list<tuple<InstNode, Expression>> iters;
  end UNTYPED_REDUCTION;

  record TYPED_REDUCTION
    Function fn;
    Type ty;
    Variability var;
    Purity purity;
    Expression exp;
    list<tuple<InstNode, Expression>> iters;
    Option<Expression> defaultExp;
    tuple<Option<Expression>, String, String> foldExp;
  end TYPED_REDUCTION;

  function instantiate
    input Absyn.ComponentRef functionName;
    input Absyn.FunctionArgs functionArgs;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output Expression callExp;
  algorithm
    callExp := match functionArgs
      case Absyn.FUNCTIONARGS() then instNormalCall(functionName, functionArgs, scope, context, info);
      case Absyn.FOR_ITER_FARG() then instIteratorCall(functionName, functionArgs, scope, context, info);
      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown call type", sourceInfo());
        then
          fail();
    end match;
  end instantiate;

  function typeCall
    input Expression callExp;
    input InstContext.Type context;
    input SourceInfo info;
    input Boolean retype = false;
    output Expression outExp;
    output Type ty;
    output Variability var;
    output Purity pur;
  protected
    NFCall call, ty_call;
    ComponentRef cref;
  algorithm
    Expression.CALL(call = call) := callExp;

    outExp := match call
      // 1. typing all the untyped calls
      case UNTYPED_CALL(ref = cref)
        algorithm
          if BuiltinCall.needSpecialHandling(call) then
            (outExp, ty, var, pur) := BuiltinCall.typeSpecial(call, context, info);
          else
            checkNotPartial(cref, context, info);
            ty_call := typeMatchNormalCall(call, context, info);
            (outExp, ty, var, pur)  := typeCallExp(ty_call);

            if InstContext.inFunction(context) and isVectorized(ty_call) then
              outExp := bindUnsubscriptedArguments(outExp, info);
            end if;
          end if;
        then
          outExp;

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          (ty_call, ty, var, pur) := typeArrayConstructor(call, context, info);
        then
          Expression.CALL(ty_call);

      case UNTYPED_REDUCTION()
        algorithm
          checkNotPartial(call.ref, context, info);
          (ty_call, ty, var, pur) := typeReduction(call, context, info);
        then
          Expression.CALL(ty_call);

      // 2. retyping already typed calls
      case TYPED_CALL() guard(retype and not BuiltinCall.needSpecialHandling(call))
        algorithm
          ty_call := retypeCall(call, context, info);
          (outExp, ty, var, pur)  := typeCallExp(ty_call);
        then
          outExp;

      // 3. not retyping already typed calls
      case TYPED_CALL()
        algorithm
          ty := call.ty;
          var := call.var;
          pur := call.purity;
        then
          callExp;

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          ty := call.ty;
          var := call.var;
          pur := call.purity;
        then
          callExp;

      case TYPED_REDUCTION()
        algorithm
          ty := call.ty;
          var := call.var;
          pur := call.purity;
        then
          callExp;

      else
        algorithm
          Error.terminate(getInstanceName() + ": " + Expression.toString(callExp), sourceInfo());
        then fail();
    end match;
  end typeCall;

  function checkNotPartial
    input ComponentRef fnRef;
    input InstContext.Type context;
    input SourceInfo info;
  algorithm
    if InstNode.isPartial(ComponentRef.node(fnRef)) and not InstContext.inRelaxed(context) then
      Error.addSourceMessage(Error.PARTIAL_FUNCTION_CALL,
        {ComponentRef.toString(fnRef)}, info);
      fail();
    end if;
  end checkNotPartial;

  function typeCallExp
    input Call ty_call;
    output Expression outExp;
    output Type ty;
    output Variability var;
    output Purity pur;
  algorithm
    ty := typeOf(ty_call);
    var := variability(ty_call);
    pur := purity(ty_call);
    if isRecordConstructor(ty_call) then
      outExp := toRecordExpression(ty_call, ty);
    else
      if Function.hasUnboxArgs(typedFunction(ty_call)) then
        outExp := Expression.CALL(unboxArgs(ty_call));
      else
        outExp := Expression.CALL(ty_call);
      end if;
      outExp := Inline.inlineCallExp(outExp);

      // The parameters of a partial function are boxed, so calling a functional
      // input argument gives a boxed value. Unbox it here so the rest of the
      // expression sees the actual type, otherwise the boxed type leaks into
      // e.g. array constructors and reductions and gives invalid code.
      if Type.isBoxed(ty) and isUnboxableType(Type.unbox(ty)) and
         Function.isFunctionPointer(typedFunction(ty_call)) then
        ty := Type.unbox(ty);
        outExp := Expression.UNBOX(outExp, ty);
      end if;
    end if;
  end typeCallExp;

  function isUnboxableType
    "Returns true for the types that the code generator knows how to unbox."
    input Type ty;
    output Boolean unboxable = Type.isScalarBuiltin(ty) or Type.isRecord(ty);
  end isUnboxableType;

  function typeNormalCall
    input output NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
  algorithm
    call := match call
      local
        InstContext.Type fn_context;

      case UNTYPED_CALL()
        algorithm
          // Strip any contexts that don't apply inside the function itself.
          fn_context := NFInstContext.FUNCTION;

          if InstContext.inAnnotation(context) then
            fn_context := InstContext.set(fn_context, NFInstContext.ANNOTATION);
          end if;

          if InstContext.inRelaxed(context) then
            fn_context := InstContext.set(fn_context, NFInstContext.RELAXED);
          end if;

          if InstContext.inScripting(context) then
            fn_context := InstContext.set(fn_context, NFInstContext.SCRIPTING);
          end if;

          Function.typeRefCache(call.ref, fn_context);
        then
          typeArgs(call, context, info);

      else
        algorithm
          Error.terminate(getInstanceName() + " got invalid function call expression", sourceInfo());
        then
          fail();
    end match;
  end typeNormalCall;

  function makeTypedCall
    input Function fn;
    input list<Expression> args;
    input Variability variability;
    input Purity purity;
    input Type returnType = fn.returnType;
    output NFCall call;
  protected
    NFCallAttributes ca;
  algorithm
    ca := NFCallAttributes.CALL_ATTR(
      Type.isTuple(returnType),
      Function.isBuiltin(fn),
      Function.isImpure(fn),
      Function.isFunctionPointer(fn),
      Function.inlineBuiltin(fn)
    );

    call := TYPED_CALL(fn, returnType, variability, purity, args, ca);
  end makeTypedCall;

  function unboxArgs
    input output NFCall call;
  protected
    Call c;
  algorithm
    () := match call
      case TYPED_CALL()
        algorithm
          call.arguments := list(Expression.unbox(arg) for arg in call.arguments);
        then
          ();

      case TYPED_ARRAY_CONSTRUCTOR(exp = Expression.CALL(call = c))
        algorithm
          call.exp := Expression.CALL(unboxArgs(c));
        then
          ();

      else ();
    end match;
  end unboxArgs;

  function typeMatchNormalCall
    input output NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
    input Boolean vectorize = true;
  protected
    NFCall argtycall;
  algorithm
    argtycall := typeNormalCall(call, context, info);
    call := matchTypedNormalCall(argtycall, context, info, vectorize);
  end typeMatchNormalCall;

  function matchTypedNormalCall
    input output NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
    input Boolean vectorize = true;
  protected
    Function func;
    list<Expression> args;
    list<TypedArg> typed_args;
    MatchedFunction matchedFunc;
    Variability var, arg_var;
    Purity pur, arg_pur;
    Type ty, arg_ty;
    Expression arg_exp;
    Boolean no_event_arg = false "true for e.g. f(noEvent(x > 0))";
  algorithm
    matchedFunc := checkMatchingFunctions(call, context, info, vectorize);

    func := matchedFunc.func;
    typed_args := matchedFunc.args;

    args := {};
    var := Variability.CONSTANT;
    pur := if Function.isImpure(func) then Purity.IMPURE else Purity.PURE;

    for a in typed_args loop
      TypedArg.TYPED_ARG(value = arg_exp, ty = arg_ty, var = arg_var, purity = arg_pur) := a;
      args := arg_exp :: args;
      var := Prefixes.variabilityMax(var, arg_var);
      pur := Prefixes.purityMin(pur, arg_pur);
      no_event_arg := no_event_arg or arg_var == Variability.CONTINUOUS and Type.isDiscrete(arg_ty);
    end for;
    args := listReverseInPlace(args);

    if not MatchedFunction.isVectorized(matchedFunc) then
      checkInputSizes(func, args, info);
    end if;

    ty := Function.returnType(func);
    ty := resolvePolymorphicReturnType(func, typed_args, ty);

    if Function.isExplicitlyImpure(func) and not InstContext.inScripting(context) then
      // Calls of impure functions must not be evaluated during translation,
      // MLS 3.7 section 12.3.
      var := Prefixes.variabilityMax(var, Variability.NON_STRUCTURAL_PARAMETER);
    elseif var == Variability.PARAMETER and Function.isExternal(func) then
      // Mark external functions with parameter expressions as non-structural,
      // to avoid them being marked as structural unnecessarily.
      var := Variability.NON_STRUCTURAL_PARAMETER;
    end if;

    if Type.isDiscrete(ty) and var == Variability.CONTINUOUS and
       not (no_event_arg or InstContext.inNoEvent(context)) then
      // Functions that return a discrete type, e.g. Integer, should probably be
      // treated as implicitly discrete if the arguments are continuous.
      var := Variability.IMPLICITLY_DISCRETE;
    end if;

    ty := evaluateCallType(ty, func, args);
    call := makeTypedCall(func, args, var, pur, ty);

    // If the matching was a vectorized one then create a map call
    // using the vectorization dim. This means going through each argument
    // and subscripting it with an iterator for each dim and creating a map call.
    if MatchedFunction.isVectorized(matchedFunc) then
      call := vectorizeCall(call, matchedFunc.mk, context, info);
    end if;
  end matchTypedNormalCall;

  function retypeCall
    input Call call;
    input InstContext.Type context;
    input SourceInfo info;
    output Call ty_call;
  protected
    InstContext.Type next_context;
    Type ty, arg_ty;
    Variability arg_var;
    Purity arg_pur;
    list<TypedArg> typed_args = {};
    list<Expression> args = {};
  algorithm
    ty_call := match call
      case TYPED_CALL() algorithm
        next_context := InstContext.set(context, NFInstContext.SUBEXPRESSION);
        for arg in listReverse(call.arguments) loop
          (arg, arg_ty, arg_var, arg_pur) := Typing.typeExp(arg, next_context, info, true);
          typed_args := TypedArg.TYPED_ARG(NONE(), arg, arg_ty, arg_var, arg_pur) :: typed_args;
          args := arg :: args;
        end for;

        ty := Function.returnType(call.fn);
        ty := resolvePolymorphicReturnType(call.fn, typed_args, ty);

        ty := evaluateCallType(ty, call.fn, args);
        // keep the Real type that typeCast gave the call, e.g. identity(n) cast to Real
        if Type.isReal(Type.arrayElementType(call.ty)) and Type.isInteger(Type.arrayElementType(ty)) then
          ty := Type.setArrayElementType(ty, Type.REAL());
        end if;
        ty_call := makeTypedCall(call.fn, args, call.var, call.purity, ty);
      then ty_call;

      else
        algorithm
          Error.terminate(getInstanceName() + " got invalid function call expression", sourceInfo());
        then
          fail();
    end match;
  end retypeCall;

  function evaluateFieldType
    "Replaces inputs and local variables of the function in the type of a field
     of a record returned by the call."
    input output Type ty;
    input Call call;
  protected
    ParameterTree ptree;
  algorithm
    () := match (ty, call)
      case (Type.ARRAY(), TYPED_CALL())
        guard List.any(ty.dimensions, isFunctionDim)
        algorithm
          ptree := buildParameterTree(call.fn, call.arguments, ParameterTree.EMPTY());

          for dim in ty.dimensions loop
            ptree := addLocalVariables(Dimension.sizeExp(dim), call.fn, ptree);
          end for;

          ty := evaluateCallType(ty, call.fn, call.arguments, ptree = ptree);
        then
          ();

      else ();
    end match;
  end evaluateFieldType;

  function typeOf
    input NFCall call;
    output Type ty;
  algorithm
    ty := match call
      case TYPED_CALL() then call.ty;
      case TYPED_ARRAY_CONSTRUCTOR() then call.ty;
      case TYPED_REDUCTION() then call.ty;
      else Type.UNKNOWN();
    end match;
  end typeOf;

  function setType
    input output NFCall call;
    input Type ty;
  algorithm
    call := match call
      case TYPED_CALL() algorithm call.ty := ty; then call;
      case TYPED_ARRAY_CONSTRUCTOR() algorithm call.ty := ty; then call;
      case TYPED_REDUCTION() algorithm call.ty := ty; then call;
    end match;
  end setType;

  function variability
    input NFCall call;
    output Variability var = Variability.CONTINUOUS;
  algorithm
    var := match call
      local
        Boolean var_set;

      case UNTYPED_CALL()
        algorithm
          var_set := true;

          if ComponentRef.isSimple(call.ref) then
            var := match ComponentRef.firstName(call.ref)
              case "change" then Variability.DISCRETE;
              case "edge" then Variability.DISCRETE;
              case "pre" then Variability.DISCRETE;
              case "ndims" then Variability.PARAMETER;
              case "cardinality" then Variability.PARAMETER;
              else algorithm var_set := false; then Variability.CONTINUOUS;
            end match;
          else
            var_set := false;
          end if;

          if not var_set then
            var := Expression.variabilityList(call.arguments);

            for narg in call.named_args loop
              var := Prefixes.variabilityMax(var, Expression.variability(Util.tuple22(narg)));
            end for;
          end if;
        then
          var;

      case UNTYPED_ARRAY_CONSTRUCTOR() then Expression.variability(call.exp);
      case UNTYPED_REDUCTION() then Expression.variability(call.exp);
      case TYPED_CALL() then call.var;
      case TYPED_ARRAY_CONSTRUCTOR() then call.var;
      case TYPED_REDUCTION() then call.var;
      else algorithm
        Error.terminate(getInstanceName() + " got untyped call", sourceInfo());
        then fail();
    end match;
  end variability;

  function purity
    input Call call;
    output Purity purity;
  algorithm
    purity := match call
      case TYPED_CALL() then call.purity;
      case TYPED_ARRAY_CONSTRUCTOR() then call.purity;
      case TYPED_REDUCTION() then call.purity;
      else Purity.PURE;
    end match;
  end purity;

  function compare
    input NFCall call1;
    input NFCall call2;
    output Integer comp;
  algorithm
    comp := AbsynUtil.pathCompare(functionName(call1), functionName(call2));

    if comp == 0 then
      comp := Expression.compareList(arguments(call1), arguments(call2));
    end if;

    if comp == 0 then
      comp := List.compare(iterators(call1), iterators(call2), compareIterator);
    end if;
  end compare;

  function compareIterator
    input tuple<InstNode, Expression> iter1;
    input tuple<InstNode, Expression> iter2;
    output Integer comp;
  protected
    InstNode n1, n2;
    Expression e1, e2;
  algorithm
    (n1, e1) := iter1;
    (n2, e2) := iter2;
    comp := stringCompare(InstNode.name(n1), InstNode.name(n2));

    if comp == 0 then
      comp := Expression.compare(e1, e2);
    end if;
  end compareIterator;

  function isExternal
    input NFCall call;
    output Boolean isExternal;
  algorithm
    isExternal := match call
      case UNTYPED_CALL() then Class.isExternalFunction(InstNode.getClass(ComponentRef.node(call.ref)));
      case ARG_TYPED_CALL() then Class.isExternalFunction(InstNode.getClass(ComponentRef.node(call.ref)));
      case TYPED_CALL() then Function.isExternal(call.fn);
      else false;
    end match;
  end isExternal;

  function isImpure
    input NFCall call;
    output Boolean isImpure;
  algorithm
    isImpure := match call
      case UNTYPED_CALL() then Function.isImpure(listHead(Function.getRefCache(call.ref)));
      case TYPED_CALL(purity = Purity.IMPURE) then Function.isImpure(call.fn);
      else false;
    end match;
  end isImpure;

  function isRecordConstructor
    input NFCall call;
    output Boolean isConstructor;
  algorithm
    isConstructor := match call
      case UNTYPED_CALL()
        then SCodeUtil.isRecord(InstNode.definition(ComponentRef.node(call.ref)));
      case TYPED_CALL() guard(not InstNode.isEmpty(InstNode.fromHandle(call.fn.node)))
        then SCodeUtil.isRecord(InstNode.definition(InstNode.fromHandle(call.fn.node)));
      else false;
    end match;
  end isRecordConstructor;

  function isExternalObjectConstructor
    input NFCall call;
    output Boolean isConstructor;
  algorithm
    isConstructor := match call
      // Only constructors may return external objects...
      case TYPED_CALL()
        then Type.isExternalObject(call.ty);
      else false;
    end match;
  end isExternalObjectConstructor;

  function isLiteral
    input Call call;
    output Boolean literal;
  protected
    function is_literal_iter
      input tuple<InstNode, Expression> iter;
      output Boolean literal = Expression.isLiteral(Util.tuple22(iter));
    end is_literal_iter;
  algorithm
    literal := match call
      case TYPED_CALL() then List.all(call.arguments, Expression.isLiteral);

      case TYPED_REDUCTION()
        then Expression.isLiteral(call.exp) and List.all(call.iters, is_literal_iter);

      case TYPED_ARRAY_CONSTRUCTOR()
        then Expression.isLiteral(call.exp) and List.all(call.iters, is_literal_iter);

      else false;
    end match;
  end isLiteral;

  function isKnownSizeFill
    input Call call;
    output Boolean res;
  protected
    function is_literal_iter
      input tuple<InstNode, Expression> iter;
      output Boolean literal = Expression.isLiteral(Util.tuple22(iter));
    end is_literal_iter;
  algorithm
    res := match call
      case TYPED_CALL() then isNamed(call, "fill") and List.all(listRest(call.arguments), Expression.isLiteral);
      case TYPED_ARRAY_CONSTRUCTOR() then List.all(call.iters, is_literal_iter);
      else false;
    end match;
  end isKnownSizeFill;

  function isReduction
    "returns true if the call is a typed reduction or if the call is a typed
    call of a function that represents an array reduction"
    input Call call;
    output Boolean b;
  algorithm
    b := match call
      case TYPED_REDUCTION() then true;
      case TYPED_CALL() then match AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn))
          case "min" then true;
          case "max" then true;
          case "sum" then true;
          case "product" then true;
          else false;
        end match;
      else false;
    end match;
  end isReduction;

  function isPositive
    "True if the return value of the function is known to be > 0, otherwise false."
    input Call call;
    output Boolean positive;
  algorithm
    positive := match call
      case TYPED_CALL()
        then match functionNameFirst(call)
          case "abs" then Expression.isNonZero(listHead(call.arguments));
          case "cosh" then true;
          case "exp" then true;
          case "max" then List.any(call.arguments, Expression.isPositive);
          case "min" then List.all(call.arguments, Expression.isPositive);
          case "sign" then Expression.isPositive(listHead(call.arguments));
          case "sinh" then Expression.isPositive(listHead(call.arguments));
          case "sqrt" then Expression.isPositive(listHead(call.arguments));
          else false;
        end match;

      else false;
    end match;
  end isPositive;

  function isNegative
    "True if the return value of the function is known to be < 0, otherwise false."
    input Call call;
    output Boolean negative;
  algorithm
    negative := match call
      case TYPED_CALL()
        then match functionNameFirst(call)
          //case "abs" then false;
          //case "cosh" then false;
          //case "exp" then false;
          case "max" then List.all(call.arguments, Expression.isNegative);
          case "min" then List.any(call.arguments, Expression.isNegative);
          case "sign" then Expression.isNegative(listHead(call.arguments));
          case "sinh" then Expression.isNegative(listHead(call.arguments));
          //case "sqrt" then false;
          else false;
        end match;

      else false;
    end match;
  end isNegative;

  function isNonPositive
    "True if the return value of the function is known to be <= 0, otherwise false."
    input Call call;
    output Boolean nonPositive;
  algorithm
    nonPositive := match call
      case TYPED_CALL()
        then match functionNameFirst(call)
          case "abs" then Expression.isZero(listHead(call.arguments));
          //case "cosh" then false;
          //case "exp" then false;
          case "max" then List.all(call.arguments, Expression.isNonPositive);
          case "min" then List.any(call.arguments, Expression.isNonPositive);
          case "sign" then Expression.isNonPositive(listHead(call.arguments));
          case "sinh" then Expression.isNonPositive(listHead(call.arguments));
          case "sqrt" then Expression.isZero(listHead(call.arguments));
          else false;
        end match;

      else false;
    end match;
  end isNonPositive;

  function isNonNegative
    "True if the return value of the function is known to be >= 0, otherwise false."
    input Call call;
    output Boolean nonNegative;
  algorithm
    nonNegative := match call
      case TYPED_CALL()
        then match functionNameFirst(call)
          case "abs" then true;
          case "cosh" then true;
          case "exp" then true;
          case "max" then List.any(call.arguments, Expression.isNonNegative);
          case "min" then List.all(call.arguments, Expression.isNonNegative);
          case "sign" then Expression.isNonNegative(listHead(call.arguments));
          case "sinh" then Expression.isNonNegative(listHead(call.arguments));
          case "sqrt" then true;
          else false;
        end match;

      else false;
    end match;
  end isNonNegative;

  function inlineType
    input NFCall call;
    output DAE.InlineType inlineTy;
  algorithm
    inlineTy := match call
      case TYPED_CALL(attributes = NFCallAttributes.CALL_ATTR(inlineType = inlineTy))
        then inlineTy;
      else DAE.InlineType.NO_INLINE();
    end match;
  end inlineType;

  function typedFunction
    input NFCall call;
    output Function fn;
  algorithm
    fn := match call
      case TYPED_CALL() then call.fn;
      case TYPED_ARRAY_CONSTRUCTOR() then NFBuiltinFuncs.ARRAY_FUNC;
      case TYPED_REDUCTION() then call.fn;
      else
        algorithm
          Error.terminate(getInstanceName() + " got untyped function", sourceInfo());
        then
          fail();
    end match;
  end typedFunction;

  function functionName
    input NFCall call;
    output Absyn.Path name;
  algorithm
    name := match call
      case UNTYPED_CALL() then ComponentRef.toPath(call.ref);
      case ARG_TYPED_CALL() then ComponentRef.toPath(call.ref);
      case TYPED_CALL() then Function.nameConsiderBuiltin(call.fn);
      case UNTYPED_ARRAY_CONSTRUCTOR() then Absyn.IDENT("array");
      case TYPED_ARRAY_CONSTRUCTOR() then Absyn.IDENT("array");
      case UNTYPED_REDUCTION() then ComponentRef.toPath(call.ref);
      case TYPED_REDUCTION() then Function.nameConsiderBuiltin(call.fn);
    end match;
  end functionName;

  function functionNameLast
    input Call call;
    output String ident = AbsynUtil.pathLastIdent(functionName(call));
  end functionNameLast;

  function functionNameFirst
    input Call call;
    output String ident = AbsynUtil.pathFirstIdent(functionName(call));
  end functionNameFirst;

  function isNamed
    input Call call;
    input String name;
    output Boolean res;
  protected
    Absyn.Path path;
  algorithm
    path := functionName(call);

    res := match path
      case Absyn.IDENT() then path.name == name;
      else false;
    end match;
  end isNamed;

  function arguments
    input NFCall call;
    output list<Expression> arguments;
  algorithm
    arguments := match call
      case UNTYPED_CALL() then call.arguments;
      case TYPED_CALL()   then call.arguments;
      case UNTYPED_ARRAY_CONSTRUCTOR() then {call.exp};
      case TYPED_ARRAY_CONSTRUCTOR() then {call.exp};
      case UNTYPED_REDUCTION() then {call.exp};
      case TYPED_REDUCTION() then {call.exp};
    end match;
  end arguments;

  function setArguments
    input output NFCall call;
    input list<Expression> arguments;
  algorithm
    call := match call
      case UNTYPED_CALL() algorithm call.arguments := arguments; then call;
      case TYPED_CALL()   algorithm call.arguments := arguments; then call;
    end match;
  end setArguments;

  function iterators
    input Call call;
    output list<tuple<InstNode, Expression>> iters;
  algorithm
    iters := match call
      case UNTYPED_ARRAY_CONSTRUCTOR() then call.iters;
      case TYPED_ARRAY_CONSTRUCTOR() then call.iters;
      case UNTYPED_REDUCTION() then call.iters;
      case TYPED_REDUCTION() then call.iters;
      else {};
    end match;
  end iterators;

  function toRecordExpression
    input NFCall call;
    input Type ty;
    output Expression exp;
  algorithm
    exp := match call
      case TYPED_CALL()
        then EvalFunction.evaluateRecordConstructor(call.fn, ty, call.arguments, evaluate = false);

      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown call", sourceInfo());
        then
          fail();

    end match;
  end toRecordExpression;

  function toString
    input NFCall call;
    output String str;
  protected
    String name, arg_str,c;
    list<InstNode> iters;
  algorithm
    str := match call
      case UNTYPED_CALL()
        algorithm
          name := ComponentRef.toString(call.ref);
          arg_str := stringDelimitList(list(Expression.toString(arg) for arg in call.arguments), ", ");
        then
          name + "(" + arg_str + ")";

      case ARG_TYPED_CALL()
        algorithm
          name := ComponentRef.toString(call.ref);
          arg_str :=
          stringDelimitList(list(Expression.toString(arg.value) for arg in call.positional_args), ", ");
          for arg in call.named_args loop
            c := if arg_str == "" then "" else ", ";
            arg_str := arg_str + c + Util.getOption(arg.name) + " = " + Expression.toString(arg.value);
          end for;
        then
          name + "(" + arg_str + ")";

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          name := AbsynUtil.pathString(Function.nameConsiderBuiltin(NFBuiltinFuncs.ARRAY_FUNC));
          arg_str := Expression.toString(call.exp);
          c := stringDelimitList(list(InstNode.name(Util.tuple21(iter)) + " in " +
            Expression.toString(Util.tuple22(iter)) for iter in call.iters), ", ");
        then
          "{" + arg_str + " for " + c + "}";

      case UNTYPED_REDUCTION()
        algorithm
          name := ComponentRef.toString(call.ref);
          arg_str := Expression.toString(call.exp);
          c := stringDelimitList(list(InstNode.name(Util.tuple21(iter)) + " in " +
            Expression.toString(Util.tuple22(iter)) for iter in call.iters), ", ");
        then
          name + "(" + arg_str + " for " + c + ")";

      case TYPED_CALL()
        algorithm
          name := AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn));
          arg_str := stringDelimitList(list(Expression.toString(arg) for arg in call.arguments), ", ");
        then
          name + "(" + arg_str + ")";

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          name := AbsynUtil.pathString(Function.nameConsiderBuiltin(NFBuiltinFuncs.ARRAY_FUNC));
          arg_str := Expression.toString(call.exp);
          c := stringDelimitList(list(InstNode.name(Util.tuple21(iter)) + " in " +
            Expression.toString(Util.tuple22(iter)) for iter in call.iters), ", ");
        then
          "{" + arg_str + " for " + c + "}";

      case TYPED_REDUCTION()
        algorithm
          name := AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn));
          arg_str := Expression.toString(call.exp);
          c := stringDelimitList(list(InstNode.name(Util.tuple21(iter)) + " in " +
            Expression.toString(Util.tuple22(iter)) for iter in call.iters), ", ");
        then
          name + "(" + arg_str + " for " + c + ")";

    end match;
  end toString;

  function toFlatString
    input NFCall call;
    input BaseModelica.OutputFormat format;
    output String str;
  protected
    String name, arg_str,c;
    list<InstNode> iters;
  algorithm
    str := match call
      case TYPED_CALL()
        algorithm
          name := AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn));
          arg_str := toFlatStringArgs(call.arguments, name, format);
        then
          if Function.isBuiltin(call.fn) then
            stringAppendList({name, "(", arg_str, ")"})
          elseif isExternalObjectConstructor(call) then
            stringAppendList({Type.toFlatString(call.ty, format), "(", arg_str, ")"})
          else
            stringAppendList({Util.makeQuotedIdentifier(name), "(", arg_str, ")"});

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          if isVectorized(call) then
            // Vectorized calls contains iterators with illegal Modelica names
            // (to avoid name conflicts), to make the flat output legal such
            // calls are reverted to their original form here.
            str := Expression.toFlatString(devectorizeCall(call), format);
          else
            name := AbsynUtil.pathString(Function.nameConsiderBuiltin(NFBuiltinFuncs.ARRAY_FUNC));
            arg_str := Expression.toFlatString(call.exp, format);
            c := stringDelimitList(list(Util.makeQuotedIdentifier(InstNode.name(Util.tuple21(iter))) + " in " +
              Expression.toFlatString(Util.tuple22(iter), format) for iter in call.iters), ", ");
            str := stringAppendList({"{", arg_str, " for ", c, "}"});
          end if;
        then
          str;

      case TYPED_REDUCTION()
        algorithm
          name := AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn));
          arg_str := Expression.toFlatString(call.exp, format);
          c := stringDelimitList(list(Util.makeQuotedIdentifier(InstNode.name(Util.tuple21(iter))) + " in " +
            Expression.toFlatString(Util.tuple22(iter), format) for iter in call.iters), ", ");
        then
          if Function.isBuiltin(call.fn) then
            stringAppendList({name, "(", arg_str, " for ", c, ")"})
          else
            stringAppendList({Util.makeQuotedIdentifier(name), "(", arg_str, " for ", c, ")"});

    end match;
  end toFlatString;

  function toFlatStringArgs
    input list<Expression> args;
    input String fnName;
    input BaseModelica.OutputFormat format;
    output String argsString;
  protected
    Expression arg1, arg2;
    list<Expression> rest_args;
  algorithm
    argsString := match fnName
      case "String"
        then match args
          case {arg1, arg2}
            then Expression.toFlatString(arg1, format) + ", format = " + Expression.toFlatString(arg2, format);

          else
            algorithm
              arg1 :: rest_args := args;
              argsString := Expression.toFlatString(arg1, format);

              if listLength(rest_args) == 3 then
                arg1 :: rest_args := rest_args;
                if not Expression.isIntegerValue(arg1, 6) then
                  argsString := argsString + ", significantDigits = " + Expression.toFlatString(arg1, format);
                end if;
              end if;

              arg1 :: rest_args := rest_args;
              if not Expression.isZero(arg1) then
                argsString := argsString + ", minimumLength = " + Expression.toFlatString(arg1, format);
              end if;

              arg1 :: rest_args := rest_args;
              if not Expression.isTrue(arg1) then
                argsString := argsString + ", leftJustified = " + Expression.toFlatString(arg1, format);
              end if;
            then
              argsString;
         end match;

      else stringDelimitList(list(Expression.toFlatString(arg, format) for arg in args), ", ");
    end match;
  end toFlatStringArgs;

  function typedString
    "Like toString, but prefixes each argument with its type as a comment."
    input NFCall call;
    output String str;
  protected
    String name, arg_str,c;
  algorithm
    str := match call
      case ARG_TYPED_CALL()
        algorithm
          name := ComponentRef.toString(call.ref);
          arg_str := stringDelimitList(list("/*" + Type.toString(arg.ty) + "*/ " +
            Expression.toString(arg.value) for arg in call.positional_args), ", ");

          for arg in call.named_args loop
            c := if arg_str == "" then "" else ", ";
            arg_str := arg_str + c + Util.getOption(arg.name) + " = /*" +
              Type.toString(arg.ty) + "*/ " + Expression.toString(arg.value);
          end for;
        then
          name + "(" + arg_str + ")";

      case TYPED_CALL()
        algorithm
          name := AbsynUtil.pathString(Function.name(call.fn));
          arg_str := stringDelimitList(list(Expression.toStringTyped(arg) for arg in call.arguments), ", ");
        then
          name + "(" + arg_str + ")";

      else toString(call);
    end match;
  end typedString;

  function toJSON
    input Call call;
    output JSON json = JSON.emptyListObject();

    function iterators_json
      input list<tuple<InstNode, Expression>> iters;
      output JSON json = JSON.emptyArray(listLength(iters));
    protected
      JSON j;
    algorithm
      for i in iters loop
        j := JSON.emptyListObject();
        j := JSON.addPair("name", JSON.makeString(InstNode.name(Util.tuple21(i))), j);
        j := JSON.addPair("range", Expression.toJSON(Util.tuple22(i)), j);
        json := JSON.addElement(j, json);
      end for;
    end iterators_json;
  protected
    Absyn.Path path;
  algorithm
    () := match call
      case TYPED_CALL()
        algorithm
          path := Function.nameConsiderBuiltin(call.fn);
          json := JSON.addPair("$kind", JSON.makeString("call"), json);
          json := JSON.addPair("name", JSON.makeString(AbsynUtil.pathString(path)), json);

          if isNamed(call, "String") then
            json := toJSONStringArgs(call.arguments, json);
          else
            json := JSON.addPair("arguments", JSON.makeArray(
              list(Expression.toJSON(a) for a in call.arguments)), json);
          end if;
        then
          ();

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          json := JSON.addPair("$kind", JSON.makeString("iterator_call"), json);
          json := JSON.addPair("name", JSON.makeString("$array"), json);
          json := JSON.addPair("exp", Expression.toJSON(call.exp), json);
          json := JSON.addPair("iterators", iterators_json(call.iters), json);
        then
          ();

      case TYPED_REDUCTION()
        algorithm
          path := Function.nameConsiderBuiltin(call.fn);
          json := JSON.addPair("$kind", JSON.makeString("iterator_call"), json);
          json := JSON.addPair("name", JSON.makeString(AbsynUtil.pathString(path)), json);
          json := JSON.addPair("exp", Expression.toJSON(call.exp), json);
          json := JSON.addPair("iterators", iterators_json(call.iters), json);
        then
          ();

      else
        algorithm
          json := JSON.addPair("$kind", JSON.makeString("call"), json);
        then
          ();

    end match;
  end toJSON;

  function toJSONStringArgs
    input list<Expression> args;
    input output JSON json;
  protected
    Integer arg_count;
    Expression value, arg;
    list<Expression> rest_args;
    list<JSON> json_args;

    function make_arg
      input String name;
      input Expression value;
      output JSON json = JSON.emptyListObject();
    algorithm
      json := JSON.addPair("$kind", JSON.makeString("named_arg"), json);
      json := JSON.addPair(name, Expression.toJSON(value), json);
    end make_arg;
  algorithm
    value :: rest_args := args;
    arg_count := listLength(rest_args);
    json_args := {Expression.toJSON(value)};

    if arg_count == 1 then
      arg :: _ := rest_args;
      json_args := make_arg("format", arg) :: json_args;
    else
      if arg_count == 3 then
        arg :: rest_args := rest_args;
        if not Expression.isIntegerValue(arg, 6) then
          json_args := make_arg("significantDigits", arg) :: json_args;
        end if;
      end if;

      arg :: rest_args := rest_args;
      if not Expression.isZero(arg) then
        json_args := make_arg("minimumLength", arg) :: json_args;
      end if;

      arg :: rest_args := rest_args;
      if not Expression.isTrue(arg) then
        json_args := make_arg("leftJustified", arg) :: json_args;
      end if;
    end if;

    json := JSON.addPair("arguments", JSON.makeList(listReverseInPlace(json_args)), json);
  end toJSONStringArgs;

  function toAbsyn
    input Call call;
    output Absyn.Exp absynCall;
  algorithm
    absynCall := match call
      local
        list<Absyn.Exp> pargs;
        list<Absyn.NamedArg> nargs;

      case UNTYPED_CALL()
        algorithm
          pargs := list(Expression.toAbsyn(arg) for arg in call.arguments);
          nargs := list(Absyn.NamedArg.NAMEDARG(Util.tuple21(arg),
            Expression.toAbsyn(Util.tuple22(arg))) for arg in call.named_args);
        then
          AbsynUtil.makeCall(ComponentRef.toAbsyn(call.ref), pargs, nargs);

      case ARG_TYPED_CALL()
        algorithm
          pargs := list(Expression.toAbsyn(arg.value) for arg in call.positional_args);
          nargs := list(Absyn.NamedArg.NAMEDARG(Util.getOption(arg.name),
            Expression.toAbsyn(arg.value)) for arg in call.named_args);
        then
          AbsynUtil.makeCall(ComponentRef.toAbsyn(call.ref), pargs, nargs);

      case TYPED_CALL()
        algorithm
          pargs := list(Expression.toAbsyn(arg) for arg in call.arguments);
        then
          AbsynUtil.makeCall(AbsynUtil.pathToCref(Function.name(call.fn)), pargs);

      case UNTYPED_ARRAY_CONSTRUCTOR()
        then Absyn.Exp.CALL(Absyn.ComponentRef.CREF_IDENT("array", {}), toAbsynIterators(call.exp, call.iters), {});

      case TYPED_ARRAY_CONSTRUCTOR()
        then Absyn.Exp.CALL(Absyn.ComponentRef.CREF_IDENT("array", {}), toAbsynIterators(call.exp, call.iters), {});

      case UNTYPED_REDUCTION()
        then Absyn.Exp.CALL(ComponentRef.toAbsyn(call.ref), toAbsynIterators(call.exp, call.iters), {});

      case TYPED_REDUCTION()
        then Absyn.Exp.CALL(AbsynUtil.pathToCref(Function.name(call.fn)), toAbsynIterators(call.exp, call.iters), {});

      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown call", sourceInfo());
        then
          fail();
    end match;
  end toAbsyn;

  function toAbsynIterators
    input Expression iterExp;
    input list<tuple<InstNode, Expression>> iters;
    output Absyn.FunctionArgs args;
  algorithm
    args := Absyn.FunctionArgs.FOR_ITER_FARG(
      Expression.toAbsyn(iterExp),
      Absyn.ReductionIterType.COMBINE(),
      list(Absyn.ForIterator.ITERATOR(
          InstNode.name(Util.tuple21(i)),
          NONE(),
          SOME(Expression.toAbsyn(Util.tuple22(i)))
        ) for i in iters));
  end toAbsynIterators;

  function toDAE
    input NFCall call;
    output DAE.Exp daeCall;
  algorithm
    // The code generation can't handle reductions/array constructors with
    // multiple iterators so we need to convert them to nested calls with one
    // iterator each. But the frontend can handle multiple iterators more
    // efficiently so we do it only just before passing them to the backend.
    daeCall := toDAE_work(expandReduction(removeFillSubscripts(call)));
  end toDAE;

  function removeFillSubscripts
    "Replaces fill(e, n)[i] with e when the range of the iterator i is 1:n. Not
     done earlier, since the flat output of a vectorized call needs the subscript."
    input output NFCall call;
  protected
    list<tuple<InstNode, list<Expression>>> iter_sizes;
  algorithm
    () := match call
      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          iter_sizes := list(iteratorSizes(i) for i in call.iters);
          call.exp := Expression.map(call.exp, function removeFillSubscript(iterSizes = iter_sizes));
        then
          ();

      case TYPED_REDUCTION()
        algorithm
          iter_sizes := list(iteratorSizes(i) for i in call.iters);
          call.exp := Expression.map(call.exp, function removeFillSubscript(iterSizes = iter_sizes));
        then
          ();

      else ();
    end match;
  end removeFillSubscripts;

  function iteratorSizes
    "Returns the sizes that the range 1:n of an iterator is known to have: n,
     and the sizes that OpenModelica.Internal.checkedSize checks n against."
    input tuple<InstNode, Expression> iter;
    output tuple<InstNode, list<Expression>> iterSizes;
  protected
    InstNode node;
    Expression range, range_end, size1, size2;
    list<Expression> sizes = {};
  algorithm
    (node, range) := iter;

    () := match range
      case Expression.RANGE(start = Expression.INTEGER(1), step = NONE(), stop = range_end)
        algorithm
          while isCheckedSizeCall(range_end) loop
            Expression.CALL(call = TYPED_CALL(arguments = {size1, size2, _})) := range_end;
            sizes := range_end :: size2 :: sizes;
            range_end := size1;
          end while;

          sizes := range_end :: sizes;
        then
          ();

      else ();
    end match;

    iterSizes := (node, sizes);
  end iteratorSizes;

  function isCheckedSizeCall
    input Expression exp;
    output Boolean res;
  protected
    Function fn;
  algorithm
    res := match exp
      case Expression.CALL(call = TYPED_CALL(fn = fn))
        then AbsynUtil.pathString(Function.name(fn)) == "OpenModelica.Internal.checkedSize";
      else false;
    end match;
  end isCheckedSizeCall;

  function removeFillSubscript
    input Expression exp;
    input list<tuple<InstNode, list<Expression>>> iterSizes;
    output Expression outExp;
  protected
    Expression fill_exp, dim;
    list<Expression> dims;
    Boolean in_range = true;
  algorithm
    outExp := match exp
      case Expression.SUBSCRIPTED_EXP(exp = Expression.CALL(call = TYPED_CALL(arguments = fill_exp :: dims)))
        guard Expression.isCallNamed(exp.exp, "fill") and listLength(exp.subscripts) == listLength(dims)
        algorithm
          for sub in exp.subscripts loop
            dim :: dims := dims;
            in_range := in_range and isIteratorInRange(sub, dim, iterSizes);
          end for;
        then
          if in_range then fill_exp else exp;

      else exp;
    end match;
  end removeFillSubscript;

  function isIteratorInRange
    "Returns true if sub is an iterator whose range is known to be 1:size."
    input Subscript sub;
    input Expression size;
    input list<tuple<InstNode, list<Expression>>> iterSizes;
    output Boolean res = false;
  protected
    InstNode iter;
    list<Expression> sizes;
  algorithm
    for it in iterSizes loop
      (iter, sizes) := it;

      if Subscript.equalsIterator(sub, iter) then
        res := List.any(sizes, function Expression.isEqual(exp2 = size));
        return;
      end if;
    end for;
  end isIteratorInRange;

  function toDAE_work
    input NFCall call;
    output DAE.Exp daeCall;
  algorithm
    daeCall := match call
      local
        String fold_id, res_id;
        Option<Expression> fold_exp;

      case TYPED_CALL()
        then DAE.CALL(
          Function.nameConsiderBuiltin(call.fn),
          list(Expression.toDAE(e) for e in call.arguments),
          NFCallAttributes.toDAE(call.attributes, call.ty));

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          fold_id := Util.getTempVariableIndex();
          res_id := Util.getTempVariableIndex();
        then
          DAE.REDUCTION(
            DAE.REDUCTIONINFO(
              Function.name(NFBuiltinFuncs.ARRAY_FUNC),
              Type.toDAE(call.ty),
              NONE(),
              fold_id,
              res_id,
              NONE()),
            Expression.toDAE(call.exp),
            list(iteratorToDAE(iter) for iter in call.iters));

      case TYPED_REDUCTION()
        algorithm
          (fold_exp, fold_id, res_id) := call.foldExp;
        then
          DAE.REDUCTION(
            DAE.REDUCTIONINFO(
              Function.name(call.fn),
              Type.toDAE(call.ty),
              Util.applyOption(call.defaultExp, Expression.toDAEValue),
              fold_id,
              res_id,
              Util.applyOption(fold_exp, function Expression.toDAE(allowEmpty = false))),
            Expression.toDAE(call.exp),
            list(iteratorToDAE(iter) for iter in call.iters));

      else
        algorithm
          Error.terminate(getInstanceName() + " got untyped call", sourceInfo());
        then
          fail();
    end match;
  end toDAE_work;

  function expandReduction
    "Turns reductions/array constructors with multiple iterators into nested
     reductions/array constructors."
    input Call call;
    output Call outCall;
  algorithm
    outCall := match call
      local
        list<tuple<InstNode, Expression>> iters;
        tuple<InstNode, Expression> iter;
        Type ty;

      case TYPED_ARRAY_CONSTRUCTOR(iters = iters)
        guard listLength(iters) > 1
        algorithm
          iter :: iters := iters;
          ty := Type.liftArrayLeftList(Expression.typeOf(call.exp),
            Type.arrayDims(Expression.typeOf(Util.tuple22(iter))));
          outCall := TYPED_ARRAY_CONSTRUCTOR(ty, call.var, call.purity, call.exp, {iter});

          for i in iters loop
            ty := Type.liftArrayLeftList(ty, Type.arrayDims(Expression.typeOf(Util.tuple22(i))));
            outCall := TYPED_ARRAY_CONSTRUCTOR(ty, call.var, call.purity, Expression.CALL(outCall), {i});
          end for;
        then
          outCall;

      case TYPED_REDUCTION(iters = iters)
        guard listLength(iters) > 1
        algorithm
          iter :: iters := iters;
          outCall := makeTypedReduction(call.fn, call.ty, call.var, call.purity,
            call.exp, {iter}, Absyn.dummyInfo);

          for i in iters loop
            outCall := makeTypedReduction(call.fn, call.ty, call.var, call.purity,
              Expression.CALL(outCall), {i}, Absyn.dummyInfo);
          end for;
        then
          outCall;

      else call;
    end match;
  end expandReduction;

  function isVectorizeable
    input NFCall call;
    output Boolean isVect;
  algorithm
    isVect := match call
      local
        String name;

      case TYPED_CALL(fn = Function.FUNCTION(path = Absyn.IDENT(name = name)))
        then match name
          case "cat" then false;
          case "der" then false;
          case "diagonal" then false;
          case "pre" then false;
          case "previous" then false;
          case "promote" then false;
          case "transpose" then false;
          else true;
        end match;

      else true;
    end match;
  end isVectorizeable;

  function retype
    input output NFCall call;
  algorithm
    () := match call
      local
        Type ty;
        list<Dimension> dims;

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          dims := {};

          for i in listReverse(call.iters) loop
            dims := listAppend(Type.arrayDims(Expression.typeOf(Util.tuple22(i))), dims);
          end for;

          call.ty := Type.liftArrayLeftList(Type.arrayElementType(call.ty), dims);
        then
          ();

      else ();
    end match;
  end retype;

  function typeCast
    input output Expression callExp;
    input Type ty;
  protected
    NFCall call;
    Type cast_ty;
  algorithm
    Expression.CALL(call = call) := callExp;

    callExp := match call
      case TYPED_CALL() guard Function.isBuiltin(call.fn)
        algorithm
          cast_ty := Type.setArrayElementType(call.ty, ty);
        then
          match AbsynUtil.pathFirstIdent(Function.name(call.fn))
            case "cat" then typeCastRestArgs(call, ty, cast_ty);
            // For 'fill' we can type cast the first argument rather than the
            // whole array that 'fill' constructs.
            case "fill" then typeCastFirstArg(call, ty, cast_ty);
            // For diagonal we can type cast the argument rather than the
            // matrix that diagonal constructs.
            case "diagonal" then typeCastArgs(call, ty, cast_ty);
            // identity has no argument to cast, it constructs a Real matrix if cast to Real.
            case "identity" then if Type.isReal(ty) then Expression.CALL(setType(call, cast_ty)) else Expression.CAST(cast_ty, callExp);
            // For DynamicSelect we type cast both of the arguments.
            case "DynamicSelect" then typeCastArgs(call, ty, cast_ty);
            // Cast the argument of matrix unless it's more expensive than casting the result.
            case "matrix" guard Type.dimensionCount(ty) <= 2 then typeCastArgs(call, ty, cast_ty);
            case "promote" then typeCastFirstArg(call, ty, cast_ty);
            case "transpose" then typeCastArgs(call, ty, cast_ty);
            // Cast the argument of vector unless it's more expensive than casting the result.
            case "vector" guard Type.dimensionCount(ty) <= 1 then typeCastArgs(call, ty, cast_ty);
            else Expression.CAST(cast_ty, callExp);
          end match;

      else Expression.typeCastGeneric(callExp, ty);
    end match;
  end typeCast;

  function typeCastArgs
    input Call call;
    input Type ty;
    input Type callTy;
    output Expression result;
  algorithm
    result := match call
      case TYPED_CALL()
        algorithm
          call.arguments := list(Expression.typeCast(arg, ty) for arg in call.arguments);
          call.ty := callTy;
        then
          Expression.CALL(call);
    end match;
  end typeCastArgs;

  function typeCastFirstArg
    input Call call;
    input Type ty;
    input Type callTy;
    output Expression result;
  algorithm
    result := match call
      case TYPED_CALL()
        algorithm
          call.arguments := Expression.typeCast(listHead(call.arguments), ty) :: listRest(call.arguments);
          call.ty := callTy;
        then
          Expression.CALL(call);
    end match;
  end typeCastFirstArg;

  function typeCastRestArgs
    input Call call;
    input Type ty;
    input Type callTy;
    output Expression result;
  algorithm
    result := match call
      case TYPED_CALL()
        algorithm
          call.arguments := listHead(call.arguments) ::
            list(Expression.typeCast(arg, ty) for arg in listRest(call.arguments));
          call.ty := callTy;
        then
          Expression.CALL(call);
    end match;
  end typeCastRestArgs;

  function containsExp
    input Call call;
    input ContainsPred func;
    output Boolean res;

    partial function ContainsPred
      input Expression exp;
      output Boolean res;
    end ContainsPred;
  algorithm
    res := match call
      local
        Expression e;

      case UNTYPED_CALL()
        algorithm
          res := Expression.listContains(call.arguments, func);

          if not res then
            for arg in call.named_args loop
              (_, e) := arg;

              if Expression.contains(e, func) then
                res := true;
                break;
              end if;
            end for;
          end if;
        then
          res;

      case ARG_TYPED_CALL()
        algorithm
          for arg in call.positional_args loop
            if Expression.contains(arg.value, func) then
              res := true;
              return;
            end if;
          end for;

          for arg in call.named_args loop
            if Expression.contains(arg.value, func) then
              res := true;
              return;
            end if;
          end for;
        then
          false;

      case TYPED_CALL() then Expression.listContains(call.arguments, func);
      case UNTYPED_ARRAY_CONSTRUCTOR()
        then Expression.contains(call.exp, func) or itersContainExp(call.iters, func);
      case TYPED_ARRAY_CONSTRUCTOR()
        then Expression.contains(call.exp, func) or itersContainExp(call.iters, func);
      case UNTYPED_REDUCTION()
        then Expression.contains(call.exp, func) or itersContainExp(call.iters, func);
      case TYPED_REDUCTION()
        then Expression.contains(call.exp, func) or itersContainExp(call.iters, func);
    end match;
  end containsExp;

  function itersContainExp
    "An iterator range is a subexpression too: `sum(x[k] for k in i:n)` uses `i`."
    input list<tuple<InstNode, Expression>> iters;
    input ContainsPred func;
    output Boolean res = false;

    partial function ContainsPred
      input Expression exp;
      output Boolean res;
    end ContainsPred;
  algorithm
    for iter in iters loop
      if Expression.contains(Util.tuple22(iter), func) then
        res := true;
        return;
      end if;
    end for;
  end itersContainExp;

  function containsExpShallow
    input Call call;
    input ContainsPred func;
    output Boolean res;

    partial function ContainsPred
      input Expression exp;
      output Boolean res;
    end ContainsPred;
  algorithm
    res := match call
      local
        Expression e;

      case UNTYPED_CALL()
        algorithm
          res := List.any(call.arguments, func);

          if not res then
            for arg in call.named_args loop
              (_, e) := arg;

              if func(e) then
                res := true;
                break;
              end if;
            end for;
          end if;
        then
          res;

      case ARG_TYPED_CALL()
        algorithm
          for arg in call.positional_args loop
            if func(arg.value) then
              res := true;
              return;
            end if;
          end for;

          for arg in call.named_args loop
            if func(arg.value) then
              res := true;
              return;
            end if;
          end for;
        then
          false;

      case TYPED_CALL() then List.any(call.arguments, func);
      case UNTYPED_ARRAY_CONSTRUCTOR() then func(call.exp);
      case TYPED_ARRAY_CONSTRUCTOR() then func(call.exp);
      case UNTYPED_REDUCTION() then func(call.exp);
      case TYPED_REDUCTION() then func(call.exp);
    end match;
  end containsExpShallow;

  function applyExp
    input Call call;
    input ApplyFunc func;

    partial function ApplyFunc
      input Expression exp;
    end ApplyFunc;
  algorithm
    () := match call
      local
        Expression e;

      case UNTYPED_CALL()
        algorithm
          Expression.applyList(call.arguments, func);

          for arg in call.named_args loop
            (_, e) := arg;
            Expression.apply(e, func);
          end for;
        then
          ();

      case ARG_TYPED_CALL()
        algorithm
          for arg in call.positional_args loop
            Expression.apply(arg.value, func);
          end for;

          for arg in call.named_args loop
            Expression.apply(arg.value, func);
          end for;
        then
          ();

      case TYPED_CALL()
        algorithm
          Expression.applyList(call.arguments, func);
        then
          ();

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          Expression.apply(call.exp, func);

          for i in call.iters loop
            Expression.apply(Util.tuple22(i), func);
          end for;
        then
          ();

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          Expression.apply(call.exp, func);

          for i in call.iters loop
            Expression.apply(Util.tuple22(i), func);
          end for;
        then
          ();

      case UNTYPED_REDUCTION()
        algorithm
          Expression.apply(call.exp, func);

          for i in call.iters loop
            Expression.apply(Util.tuple22(i), func);
          end for;
        then
          ();

      case TYPED_REDUCTION()
        algorithm
          Expression.apply(call.exp, func);

          for i in call.iters loop
            Expression.apply(Util.tuple22(i), func);
          end for;

          Expression.applyOpt(call.defaultExp, func);
          Expression.applyOpt(Util.tuple31(call.foldExp), func);
        then
          ();
    end match;
  end applyExp;

  function applyExpShallow
    input Call call;
    input ApplyFunc func;

    partial function ApplyFunc
      input Expression exp;
    end ApplyFunc;
  algorithm
    () := match call
      local
        Expression e;

      case UNTYPED_CALL()
        algorithm
          Expression.applyListShallow(call.arguments, func);

          for arg in call.named_args loop
            (_, e) := arg;
            func(e);
          end for;
        then
          ();

      case ARG_TYPED_CALL()
        algorithm
          for arg in call.positional_args loop
            func(arg.value);
          end for;

          for arg in call.named_args loop
            func(arg.value);
          end for;
        then
          ();

      case TYPED_CALL()
        algorithm
          Expression.applyListShallow(call.arguments, func);
        then
          ();

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          func(call.exp);

          for i in call.iters loop
            func(Util.tuple22(i));
          end for;
        then
          ();

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          func(call.exp);

          for i in call.iters loop
            func(Util.tuple22(i));
          end for;
        then
          ();

      case UNTYPED_REDUCTION()
        algorithm
          func(call.exp);

          for i in call.iters loop
            func(Util.tuple22(i));
          end for;
        then
          ();

      case TYPED_REDUCTION()
        algorithm
          func(call.exp);

          for i in call.iters loop
            func(Util.tuple22(i));
          end for;

          Expression.applyShallowOpt(call.defaultExp, func);
          Expression.applyShallowOpt(Util.tuple31(call.foldExp), func);
        then
          ();
    end match;
  end applyExpShallow;

  function foldExp<ArgT>
    input Call call;
    input FoldFunc func;
    input output ArgT foldArg;

    partial function FoldFunc
      input Expression exp;
      input output ArgT arg;
    end FoldFunc;
  algorithm
    () := match call
      local
        Expression e;

      case UNTYPED_CALL()
        algorithm
          foldArg := Expression.foldList(call.arguments, func, foldArg);

          for arg in call.named_args loop
            (_, e) := arg;
            foldArg := Expression.fold(e, func, foldArg);
          end for;
        then
          ();

      case ARG_TYPED_CALL()
        algorithm
          for arg in call.positional_args loop
            foldArg := Expression.fold(arg.value, func, foldArg);
          end for;

          for arg in call.named_args loop
            foldArg := Expression.fold(arg.value, func, foldArg);
          end for;
        then
          ();

      case TYPED_CALL()
        algorithm
          foldArg := Expression.foldList(call.arguments, func, foldArg);
        then
          ();

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          foldArg := Expression.fold(call.exp, func, foldArg);

          for i in call.iters loop
            foldArg := Expression.fold(Util.tuple22(i), func, foldArg);
          end for;
        then
          ();

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          foldArg := Expression.fold(call.exp, func, foldArg);

          for i in call.iters loop
            foldArg := Expression.fold(Util.tuple22(i), func, foldArg);
          end for;
        then
          ();

      case UNTYPED_REDUCTION()
        algorithm
          foldArg := Expression.fold(call.exp, func, foldArg);

          for i in call.iters loop
            foldArg := Expression.fold(Util.tuple22(i), func, foldArg);
          end for;
        then
          ();

      case TYPED_REDUCTION()
        algorithm
          foldArg := Expression.fold(call.exp, func, foldArg);

          for i in call.iters loop
            foldArg := Expression.fold(Util.tuple22(i), func, foldArg);
          end for;

          foldArg := Expression.foldOpt(call.defaultExp, func, foldArg);
          foldArg := Expression.foldOpt(Util.tuple31(call.foldExp), func, foldArg);
        then
          ();
    end match;
  end foldExp;

  function mapExp
    input Call call;
    input MapFunc func;
    output Call outCall;

    partial function MapFunc
      input output Expression e;
    end MapFunc;
  algorithm
    outCall := match call
      local
        list<Expression> args;
        list<NamedArg> nargs;
        list<TypedArg> targs, tnargs;
        String s;
        Expression e;
        list<tuple<InstNode, Expression>> iters;
        Option<Expression> default_exp;
        tuple<Option<Expression>, String, String> fold_exp;
        Option<Expression> fold_opt;

      case UNTYPED_CALL()
        algorithm
          args := list(Expression.map(arg, func) for arg in call.arguments);
          nargs := {};

          for arg in call.named_args loop
            (s, e) := arg;
            e := Expression.map(e, func);
            nargs := (s, e) :: nargs;
          end for;
        then
          UNTYPED_CALL(call.ref, args, listReverse(nargs));

      case ARG_TYPED_CALL()
        algorithm
          targs := {};
          tnargs := {};

          for arg in call.positional_args loop
            arg.value := Expression.map(arg.value, func);
            targs := arg :: targs;
          end for;

          for arg in call.named_args loop
            arg.value := Expression.map(arg.value, func);
            tnargs := arg :: tnargs;
          end for;
        then
          ARG_TYPED_CALL(call.ref, listReverse(targs), listReverse(tnargs));

      case TYPED_CALL()
        algorithm
          args := List.mapCheckReferenceEq(call.arguments, function Expression.map(func = func));
        then
          if referenceEq(call.arguments, args) then call
            else TYPED_CALL(call.fn, call.ty, call.var, call.purity, args, call.attributes);

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          e := Expression.map(call.exp, func);
          iters := mapIteratorsExp(call.iters, func);
        then
          if referenceEq(call.exp, e) and referenceEq(call.iters, iters) then call
            else UNTYPED_ARRAY_CONSTRUCTOR(e, iters);

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          e := Expression.map(call.exp, func);
          iters := mapIteratorsExp(call.iters, func);
        then
          if referenceEq(call.exp, e) and referenceEq(call.iters, iters) then call
            else TYPED_ARRAY_CONSTRUCTOR(call.ty, call.var, call.purity, e, iters);

      case UNTYPED_REDUCTION()
        algorithm
          e := Expression.map(call.exp, func);
          iters := mapIteratorsExp(call.iters, func);
        then
          if referenceEq(call.exp, e) and referenceEq(call.iters, iters) then call
            else UNTYPED_REDUCTION(call.ref, e, iters);

      case TYPED_REDUCTION()
        algorithm
          e := Expression.map(call.exp, func);
          iters := mapIteratorsExp(call.iters, func);
          default_exp := Expression.mapOpt(call.defaultExp, func);
          fold_opt := Expression.mapOpt(Util.tuple31(call.foldExp), func);
          fold_exp := if referenceEq(fold_opt, Util.tuple31(call.foldExp)) then call.foldExp
            else (fold_opt, Util.tuple32(call.foldExp), Util.tuple33(call.foldExp));
        then
          if referenceEq(call.exp, e) and referenceEq(call.iters, iters) and
             referenceEq(call.defaultExp, default_exp) and referenceEq(call.foldExp, fold_exp) then call
            else TYPED_REDUCTION(call.fn, call.ty, call.var, call.purity, e, iters, default_exp, fold_exp);

    end match;
  end mapExp;

  function mapIteratorsExp
    input list<tuple<InstNode, Expression>> iters;
    input MapFunc func;
    output list<tuple<InstNode, Expression>> outIters = {};

    partial function MapFunc
      input output Expression e;
    end MapFunc;
  protected
    InstNode node;
    Expression exp, new_exp;
    Boolean changed = false;
  algorithm
    for i in iters loop
      (node, exp) := i;
      new_exp := Expression.map(exp, func);
      changed := changed or not referenceEq(new_exp, exp);
      outIters := (if referenceEq(new_exp, exp) then i else (node, new_exp)) :: outIters;
    end for;

    outIters := if changed then listReverseInPlace(outIters) else iters;
  end mapIteratorsExp;

  function mapExpShallow
    input Call call;
    input MapFunc func;
    output Call outCall;

    partial function MapFunc
      input output Expression e;
    end MapFunc;
  algorithm
    outCall := match call
      local
        list<Expression> args;
        list<NamedArg> nargs;
        list<TypedArg> targs, tnargs;
        String s;
        Expression e;
        list<tuple<InstNode, Expression>> iters;
        Option<Expression> default_exp;
        tuple<Option<Expression>, String, String> fold_exp;

      case UNTYPED_CALL()
        algorithm
          args := list(func(arg) for arg in call.arguments);
          nargs := {};

          for arg in call.named_args loop
            (s, e) := arg;
            e := func(e);
            nargs := (s, e) :: nargs;
          end for;
        then
          UNTYPED_CALL(call.ref, args, listReverse(nargs));

      case ARG_TYPED_CALL()
        algorithm
          targs := {};
          tnargs := {};

          for arg in call.positional_args loop
            arg.value := func(arg.value);
            targs := arg :: targs;
          end for;

          for arg in call.named_args loop
            arg.value := func(arg.value);
            tnargs := arg :: tnargs;
          end for;
        then
          ARG_TYPED_CALL(call.ref, listReverse(targs), listReverse(tnargs));

      case TYPED_CALL()
        algorithm
          args := list(func(arg) for arg in call.arguments);
        then
          TYPED_CALL(call.fn, call.ty, call.var, call.purity, args, call.attributes);

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          e := func(call.exp);
          iters := mapIteratorsExpShallow(call.iters, func);
        then
          UNTYPED_ARRAY_CONSTRUCTOR(e, iters);

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          e := func(call.exp);
          iters := mapIteratorsExpShallow(call.iters, func);
        then
          TYPED_ARRAY_CONSTRUCTOR(call.ty, call.var, call.purity, e, iters);

      case UNTYPED_REDUCTION()
        algorithm
          e := func(call.exp);
          iters := mapIteratorsExpShallow(call.iters, func);
        then
          UNTYPED_REDUCTION(call.ref, e, iters);

      case TYPED_REDUCTION()
        algorithm
          e := func(call.exp);
          iters := mapIteratorsExpShallow(call.iters, func);
          default_exp := Expression.mapShallowOpt(call.defaultExp, func);
          fold_exp := Util.applyTuple31(call.foldExp, function Expression.mapShallowOpt(func = func));
        then
          TYPED_REDUCTION(call.fn, call.ty, call.var, call.purity, e, iters, default_exp, fold_exp);

    end match;
  end mapExpShallow;

  function mapIteratorsExpShallow
    input list<tuple<InstNode, Expression>> iters;
    input MapFunc func;
    output list<tuple<InstNode, Expression>> outIters = {};

    partial function MapFunc
      input output Expression e;
    end MapFunc;
  protected
    InstNode node;
    Expression exp, new_exp;
  algorithm
    for i in iters loop
      (node, exp) := i;
      new_exp := func(exp);
      outIters := (if referenceEq(new_exp, exp) then i else (node, new_exp)) :: outIters;
    end for;

    outIters := listReverseInPlace(outIters);
  end mapIteratorsExpShallow;

  function mapFoldExp<ArgT>
    input Call call;
    input MapFunc func;
          output Call outCall;
    input output ArgT foldArg;

    partial function MapFunc
      input output Expression e;
      input output ArgT arg;
    end MapFunc;
  algorithm
    outCall := match call
      local
        list<Expression> args;
        list<NamedArg> nargs;
        list<TypedArg> targs, tnargs;
        String s;
        Expression e;
        list<tuple<InstNode, Expression>> iters;
        Option<Expression> default_exp;
        tuple<Option<Expression>, String, String> fold_exp;
        Option<Expression> oe;

      case UNTYPED_CALL()
        algorithm
          (args, foldArg) := List.map1Fold(call.arguments, Expression.mapFold, func, foldArg);
          nargs := {};

          for arg in call.named_args loop
            (s, e) := arg;
            (e, foldArg) := Expression.mapFold(e, func, foldArg);
            nargs := (s, e) :: nargs;
          end for;
        then
          UNTYPED_CALL(call.ref, args, listReverse(nargs));

      case ARG_TYPED_CALL()
        algorithm
          targs := {};
          tnargs := {};

          for arg in call.positional_args loop
            (e, foldArg) := Expression.mapFold(arg.value, func, foldArg);
            arg.value := e;
            targs := arg :: targs;
          end for;

          for arg in call.named_args loop
            (e, foldArg) := Expression.mapFold(arg.value, func, foldArg);
            arg.value := e;
            targs := arg :: targs;
          end for;
        then
          ARG_TYPED_CALL(call.ref, listReverse(targs), listReverse(tnargs));

      case TYPED_CALL()
        algorithm
          (args, foldArg) := List.map1Fold(call.arguments, Expression.mapFold, func, foldArg);
        then
          TYPED_CALL(call.fn, call.ty, call.var, call.purity, args, call.attributes);

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          (e, foldArg) := Expression.mapFold(call.exp, func, foldArg);
          (iters, foldArg) := mapFoldIteratorsExp(call.iters, func, foldArg);
        then
          UNTYPED_ARRAY_CONSTRUCTOR(e, iters);

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          (e, foldArg) := Expression.mapFold(call.exp, func, foldArg);
          (iters, foldArg) := mapFoldIteratorsExp(call.iters, func, foldArg);
        then
          TYPED_ARRAY_CONSTRUCTOR(call.ty, call.var, call.purity, e, iters);

      case UNTYPED_REDUCTION()
        algorithm
          (e, foldArg) := Expression.mapFold(call.exp, func, foldArg);
          (iters, foldArg) := mapFoldIteratorsExp(call.iters, func, foldArg);
        then
          UNTYPED_REDUCTION(call.ref, e, iters);

      case TYPED_REDUCTION()
        algorithm
          (e, foldArg) := Expression.mapFold(call.exp, func, foldArg);
          (iters, foldArg) := mapFoldIteratorsExp(call.iters, func, foldArg);
          (default_exp, foldArg) := Expression.mapFoldOpt(call.defaultExp, func, foldArg);
          oe := Util.tuple31(call.foldExp);

          if isSome(oe) then
            (oe, foldArg) := Expression.mapFoldOpt(oe, func, foldArg);
            fold_exp := Util.applyTuple31(call.foldExp, function Util.replace(arg = oe));
          else
            fold_exp := call.foldExp;
          end if;
        then
          TYPED_REDUCTION(call.fn, call.ty, call.var, call.purity, e, iters, default_exp, fold_exp);
    end match;
  end mapFoldExp;

  function mapFoldIteratorsExp<ArgT>
    input list<tuple<InstNode, Expression>> iters;
    input MapFunc func;
          output list<tuple<InstNode, Expression>> outIters = {};
    input output ArgT arg;

    partial function MapFunc
      input output Expression e;
      input output ArgT arg;
    end MapFunc;
  protected
    InstNode node;
    Expression exp, new_exp;
  algorithm
    for i in iters loop
      (node, exp) := i;
      (new_exp, arg) := Expression.mapFold(exp, func, arg);
      outIters := (if referenceEq(new_exp, exp) then i else (node, new_exp)) :: outIters;
    end for;

    outIters := listReverseInPlace(outIters);
  end mapFoldIteratorsExp;

  function mapFoldExpShallow<ArgT>
    input Call call;
    input MapFunc func;
          output Call outCall;
    input output ArgT foldArg;

    partial function MapFunc
      input output Expression e;
      input output ArgT arg;
    end MapFunc;
  algorithm
    outCall := match call
      local
        list<Expression> args;
        list<NamedArg> nargs;
        list<TypedArg> targs, tnargs;
        String s;
        Expression e;
        list<tuple<InstNode, Expression>> iters;
        Option<Expression> default_exp;
        tuple<Option<Expression>, String, String> fold_exp;
        Option<Expression> oe;

      case UNTYPED_CALL()
        algorithm
          (args, foldArg) := List.mapFold(call.arguments, func, foldArg);
          nargs := {};

          for arg in call.named_args loop
            (s, e) := arg;
            (e, foldArg) := func(e, foldArg);
            nargs := (s, e) :: nargs;
          end for;
        then
          UNTYPED_CALL(call.ref, args, listReverse(nargs));

      case ARG_TYPED_CALL()
        algorithm
          targs := {};
          tnargs := {};

          for arg in call.positional_args loop
            (e, foldArg) := func(arg.value, foldArg);
            arg.value := e;
            targs := arg :: targs;
          end for;

          for arg in call.named_args loop
            (e, foldArg) := func(arg.value, foldArg);
            arg.value := e;
            targs := arg :: targs;
          end for;
        then
          ARG_TYPED_CALL(call.ref, listReverse(targs), listReverse(tnargs));

      case TYPED_CALL()
        algorithm
          (args, foldArg) := List.mapFold(call.arguments, func, foldArg);
        then
          TYPED_CALL(call.fn, call.ty, call.var, call.purity, args, call.attributes);

      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          (e, foldArg) := func(call.exp, foldArg);
          iters := mapFoldIteratorsExpShallow(call.iters, func, foldArg);
        then
          UNTYPED_ARRAY_CONSTRUCTOR(e, iters);

      case TYPED_ARRAY_CONSTRUCTOR()
        algorithm
          (e, foldArg) := func(call.exp, foldArg);
          iters := mapFoldIteratorsExpShallow(call.iters, func, foldArg);
        then
          TYPED_ARRAY_CONSTRUCTOR(call.ty, call.var, call.purity, e, iters);

      case UNTYPED_REDUCTION()
        algorithm
          (e, foldArg) := func(call.exp, foldArg);
          iters := mapFoldIteratorsExpShallow(call.iters, func, foldArg);
        then
          UNTYPED_REDUCTION(call.ref, e, iters);

      case TYPED_REDUCTION()
        algorithm
          (e, foldArg) := func(call.exp, foldArg);
          iters := mapFoldIteratorsExpShallow(call.iters, func, foldArg);
          (default_exp, foldArg) := Expression.mapFoldOptShallow(call.defaultExp, func, foldArg);
          oe := Util.tuple31(call.foldExp);

          if isSome(oe) then
            (oe, foldArg) := Expression.mapFoldOptShallow(oe, func, foldArg);
            fold_exp := Util.applyTuple31(call.foldExp, function Util.replace(arg = oe));
          else
            fold_exp := call.foldExp;
          end if;
        then
          TYPED_REDUCTION(call.fn, call.ty, call.var, call.purity, e, iters, default_exp, fold_exp);

    end match;
  end mapFoldExpShallow;

  function mapFoldIteratorsExpShallow<ArgT>
    input list<tuple<InstNode, Expression>> iters;
    input MapFunc func;
          output list<tuple<InstNode, Expression>> outIters = {};
    input output ArgT arg;

    partial function MapFunc
      input output Expression e;
      input output ArgT arg;
    end MapFunc;
  protected
    InstNode node;
    Expression exp, new_exp;
  algorithm
    for i in iters loop
      (node, exp) := i;
      (new_exp, arg) := func(exp, arg);
      outIters := (if referenceEq(new_exp, exp) then i else (node, new_exp)) :: outIters;
    end for;

    outIters := listReverseInPlace(outIters);
  end mapFoldIteratorsExpShallow;

  function toArrayConstructor
    "tries to make an array constructor from any call"
    input Call iCall;
    input Pointer<Integer> index_ptr;
    output Call oCall;
  algorithm
    oCall := match iCall
      local
        InstNode iter_name;
        Expression start, body, iter_range;
        Option<Expression> step;
        list<Expression> rest;
        list<tuple<InstNode, Expression>> iterators = {};
        Call body_call;
        Integer index;

      case TYPED_CALL() then match AbsynUtil.pathString(Function.nameConsiderBuiltin(iCall.fn))
        case "fill" algorithm
          index         := Pointer.access(index_ptr);
          body :: rest  := iCall.arguments;
          start         := Expression.INTEGER(1);
          step          := NONE();
          for stop in listReverse(rest) loop
            iter_name   := InstNode.newIndexedIterator(index, "f");
            iter_range  := Expression.makeRange(start, step, stop);
            iterators   := (iter_name, iter_range) :: iterators;
            index       := index + 1;
          end for;

          // if there are nested calls, combine them
          (body, iterators) := match body
            case Expression.CALL(call = body_call as TYPED_ARRAY_CONSTRUCTOR()) algorithm
            then (body_call.exp, listAppend(iterators, listReverse(body_call.iters)));
            else (body, iterators);
          end match;

          Pointer.update(index_ptr, index);
        then TYPED_ARRAY_CONSTRUCTOR(iCall.ty, iCall.var, iCall.purity, body, listReverse(iterators));
        else iCall;
      end match;
      else iCall;
    end match;
  end toArrayConstructor;

  function isConnectionsOperator
    input Call call;
    output Boolean isOp;
  algorithm
    isOp := match call
      case TYPED_CALL()
        then Function.isBuiltin(call.fn) and AbsynUtil.pathFirstIdent(Function.name(call.fn)) == "Connections";
      else false;
    end match;
  end isConnectionsOperator;

  function isConnectionGraphDefinition
    input Call call;
    output Boolean res;
  protected
    String name;

    function is_def
      input String name;
      output Boolean res;
    algorithm
      res := match name
        case "branch" then true;
        case "root" then true;
        case "potentialRoot" then true;
        case "uniqueRoot" then true;
        else false;
      end match;
    end is_def;
  algorithm
    res := match call
      case TYPED_CALL()
        guard Function.isBuiltin(call.fn)
        then match Function.name(call.fn)
               case Absyn.Path.QUALIFIED("Connections", Absyn.Path.IDENT(name))
                 then is_def(name);
               else false;
             end match;

      // Also handle untyped calls, because connection operators in invalid
      // if-branches might not be typed.
      case UNTYPED_CALL()
        guard ComponentRef.isQualified(call.ref) and
              ComponentRef.firstName(ComponentRef.rest(call.ref)) == "Connections"
        then is_def(ComponentRef.firstName(call.ref));

      else false;
    end match;
  end isConnectionGraphDefinition;

  function isConnectionGraphQuery
    input Call call;
    output Boolean res;
  protected
    String name;
  algorithm
    res := match call
      case TYPED_CALL()
        guard Function.isBuiltin(call.fn)
        then match Function.name(call.fn)
               case Absyn.Path.IDENT("cardinality") then true;
               case Absyn.Path.QUALIFIED("Connections", Absyn.Path.IDENT(name))
                 then match name
                     case "rooted" then true;
                     case "isRoot" then true;
                     case "uniqueRootIndices" then true;
                     else false;
                 end match;
               else false;
             end match;
      else false;
    end match;
  end isConnectionGraphQuery;

  function isStreamOperator
    input Call call;
    output Boolean isOp;
  protected
    String name;
  algorithm
    isOp := match call
      case TYPED_CALL()
        guard Function.isBuiltin(call.fn)
        algorithm
          name := functionNameFirst(call);
        then
          name == "actualStream" or name == "inStream";

      else false;
    end match;
  end isStreamOperator;

  function isCardinality
    input Call call;
    output Boolean isCardinality;
  algorithm
    isCardinality := match call
      case TYPED_CALL() guard Function.isBuiltin(call.fn)
        then functionNameFirst(call) == "cardinality";
      else false;
    end match;
  end isCardinality;

protected
  function instNormalCall
    input Absyn.ComponentRef functionName;
    input Absyn.FunctionArgs functionArgs;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output Expression callExp;
  protected
    ComponentRef fn_ref;
    list<Expression> args;
    list<NamedArg> named_args;
    String name;
  algorithm

    name := AbsynUtil.crefFirstIdent(functionName);

    // try to inst the parameters
    try
      (args, named_args) := instArgs(functionArgs, scope, context, info,
        lookupScriptingInputs(functionName, scope, context, info));
    else
      // didn't work, is this DynamicSelect dynamic part?! #5631
      if InstContext.inAnnotation(context) and not InstContext.inInstanceAPI(context) and
         stringEq(name, "DynamicSelect") then
        // return just the first part of DynamicSelect
        callExp := match functionArgs
           case Absyn.FUNCTIONARGS() then
             Inst.instExp(listHead(functionArgs.args), scope, context, info);
        end match;
        return;
      else
        fail();
      end if;
    end try;

    callExp := match name
      // size creates Expression.SIZE instead of Expression.CALL.
      case "size" then BuiltinCall.makeSizeExp(args, named_args, info);
      // array() call with no iterators creates Expression.ARRAY instead of Expression.CALL.
      // If it had iterators then it will not reach here. The args would have been parsed to
      // Absyn.FOR_ITER_FARG and that is handled in instIteratorCall.
      case "array" then BuiltinCall.makeArrayExp(args, named_args, info);
      // getInstanceName is normally derived from the prefix during the flattening,
      // but sometimes the call is constant evaluated instead (e.g. when it's used
      // in a package). So we create an expression here that contains the scope.
      case "getInstanceName" then Expression.INSTANCE_NAME(scope);

      else
        algorithm
          fn_ref := Function.instFunction(functionName, scope, context, info);
        then
          Expression.CALL(UNTYPED_CALL(fn_ref, args, named_args));

    end match;
  end instNormalCall;

  function instArgs
    input Absyn.FunctionArgs args;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    input list<InstNode> scriptingInputs = {} "See lookupScriptingInputs.";
    output list<Expression> posArgs;
    output list<NamedArg> namedArgs;
  protected
    list<InstNode> rest_inputs = scriptingInputs;
    Option<InstNode> input_node;
  algorithm
    (posArgs, namedArgs) := match args
      case Absyn.FUNCTIONARGS()
        algorithm
          if listEmpty(scriptingInputs) then
            posArgs := list(Inst.instExp(a, scope, context, info) for a in args.args);
          else
            posArgs := {};

            for a in args.args loop
              if listEmpty(rest_inputs) then
                input_node := NONE();
              else
                input_node := SOME(listHead(rest_inputs));
                rest_inputs := listRest(rest_inputs);
              end if;

              posArgs := instCodeArg(a, input_node, scope, context, info) :: posArgs;
            end for;

            posArgs := listReverseInPlace(posArgs);
          end if;

          namedArgs := list(instNamedArg(a, scope, context, info, scriptingInputs) for a in args.argNames);
        then
          (posArgs, namedArgs);

      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown function args", sourceInfo());
        then
          fail();
    end match;
  end instArgs;

  function instNamedArg
    input Absyn.NamedArg absynArg;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    input list<InstNode> scriptingInputs;
    output NamedArg arg;
  protected
    String name;
    Absyn.Exp exp;
  algorithm
    Absyn.NAMEDARG(argName = name, argValue = exp) := absynArg;

    if listEmpty(scriptingInputs) then
      arg := (name, Inst.instExp(exp, scope, context, info));
    else
      arg := (name, instCodeArg(exp, List.findOption(scriptingInputs, function InstNode.isNamed(name = name)),
        scope, context, info));
    end if;
  end instNamedArg;

  function isNameCall
    "Whether a call other than der is passed for a name, which is evaluated
     rather than quoted, e.g. val(stringVariableName(\"x\"), 0.1)."
    input Absyn.Exp exp;
    input Type ty;
    output Boolean res;
  algorithm
    res := match exp
      case Absyn.CALL(function_ = Absyn.CREF_IDENT(name = "der")) then false;
      case Absyn.CALL() then listMember(Type.codeName(ty), {"TypeName", "VariableName", "VariableNames"});
      else false;
    end match;
  end isNameCall;

  function scriptCode
    "A name of a script variable that holds a type or variable name stands for
     that name, as e.g. in val(v, 0.1) with v := stringVariableName(\"x\")."
    input Absyn.Exp exp;
    output Absyn.Exp outExp = exp;
  protected
    Absyn.ComponentRef cref;
    ScriptValue value;
  algorithm
    if not AbsynUtil.isCref(exp) then
      return;
    end if;

    Absyn.CREF(componentRef = cref) := exp;
    if not AbsynUtil.crefIsIdent(cref) or AbsynUtil.crefHasSubscripts(cref) then
      return;
    end if;

    try
      value := NFScriptVariables.get(AbsynUtil.crefFirstIdent(cref));

      outExp := match value
        local
          Absyn.ComponentRef name;
          Absyn.Path path;
        case ScriptValue.LITERAL(exp = Expression.CODE(code = Absyn.C_VARIABLENAME(name))) then Absyn.CREF(name);
        case ScriptValue.LITERAL(exp = Expression.CODE(code = Absyn.C_TYPENAME(path)))
          then Absyn.CREF(AbsynUtil.pathToCref(path));
        else exp;
      end match;
    else
    end try;
  end scriptCode;

  function instCodeArg
    "Quotes the argument of a $Code input, or instantiates any other."
    input Absyn.Exp exp;
    input Option<InstNode> inputNode;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output Expression arg;
  protected
    Type ty;
  algorithm
    if isSome(inputNode) then
      ty := InstNode.getType(Component.classInstance(InstNode.component(Util.getOption(inputNode))));

      if Type.codeName(ty) <> "" and not isNameCall(exp, ty) and not isValueName(exp, scope) then
        arg := Expression.quoteCode(scriptCode(exp), ty, info);
        return;
      end if;
    end if;

    arg := Inst.instExp(exp, scope, context, info);
  end instCodeArg;

  function isValueName
    "Whether a name passed for a $Code input stands for a value rather than
     for itself: an iterator, e.g. getSourceFile(cl) in
     {getSourceFile(cl) for cl in getClassNames()}, or a subscripted script
     variable, e.g. cls[i]."
    input Absyn.Exp exp;
    input InstNode scope;
    output Boolean res = false;
  protected
    Absyn.ComponentRef cref;
    String name;
    InstNode s = scope, parent;
    list<InstNode> locals;
  algorithm
    if not AbsynUtil.isCref(exp) then
      return;
    end if;

    Absyn.CREF(componentRef = cref) := exp;
    name := AbsynUtil.crefFirstIdent(cref);

    // Only the iterator scopes are searched, a general lookup could load a
    // library for a class name.
    while InstNode.isImplicit(s) loop
      InstNode.IMPLICIT_SCOPE(parentScope = parent, locals = locals) := s;

      if List.any(locals, function InstNode.isNamed(name = name)) then
        res := true;
        return;
      end if;

      s := parent;
    end while;

    res := AbsynUtil.crefHasSubscripts(cref) and NFScriptVariables.contains(name);
  end isValueName;

  function lookupScriptingInputs
    "In a script, returns the inputs of the OpenModelica.Scripting function a
     call names, or nothing for any other function or outside a script.
     instArgs quotes the arguments of $Code inputs rather than instantiating
     them, e.g. the class name in simulate(M)."
    input Absyn.ComponentRef functionName;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output list<InstNode> inputs = {};
  protected
    ComponentRef fn_ref;
    InstNode fn_node;
    list<Function> fns;
    Function fn;
  algorithm
    if not InstContext.inScripting(context) then
      return;
    end if;

    try
      fn_ref := Lookup.lookupFunctionNameSilent(functionName, scope, context);
      fn_node := ComponentRef.node(fn_ref);
      true := InstNode.isClass(fn_node);
      true := Function.isScriptingNode(fn_node);
    else
      return;
    end try;

    fn_ref := Function.instFunction(functionName, scope, context, info);
    fns := Function.getCachedFuncs(ComponentRef.node(fn_ref));

    if listLength(fns) == 1 then
      fn := listHead(fns);
      inputs := fn.inputs;
    end if;
  end lookupScriptingInputs;

  function instIteratorCall
    input Absyn.ComponentRef functionName;
    input Absyn.FunctionArgs functionArgs;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output Expression callExp;
  protected
    Absyn.ComponentRef fn_name;
    ComponentRef fn_ref;
    Expression exp;
    list<tuple<InstNode, Expression>> iters;
  algorithm
    // The parser turns {exp for i in ...} into $array(exp for i in ...), but we
    // change it to just array here so we can handle array constructors uniformly.
    fn_name := match functionName
      case Absyn.CREF_IDENT("$array") then Absyn.CREF_IDENT("array", {});
      else functionName;
    end match;

    (exp, iters) := instIteratorCallArgs(functionArgs, scope, context, info);

    if AbsynUtil.crefFirstIdent(fn_name) == "array" then
      callExp := Expression.CALL(UNTYPED_ARRAY_CONSTRUCTOR(exp, iters));
    else
      fn_ref := Function.instFunction(fn_name, scope, context, info);
      callExp := Expression.CALL(UNTYPED_REDUCTION(fn_ref, exp, iters));
    end if;
  end instIteratorCall;

  function instIteratorCallArgs
    input Absyn.FunctionArgs args;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output Expression exp;
    output list<tuple<InstNode, Expression>> iters;
  algorithm
    () := match args
      local
        InstNode for_scope;

      case Absyn.FOR_ITER_FARG()
        algorithm
          (for_scope, iters) := instIterators(args.iterators, scope, context, info);
          exp := Inst.instExp(args.exp, for_scope, context, info);
        then
          ();
    end match;
  end instIteratorCallArgs;

  function instIterators
    input list<Absyn.ForIterator> inIters;
    input InstNode scope;
    input InstContext.Type context;
    input SourceInfo info;
    output InstNode outScope = scope;
    output list<tuple<InstNode, Expression>> outIters = {};
  protected
    Expression range;
    InstNode iter, range_node;
    Type ty;
  algorithm
    for i in listReverse(inIters) loop
      if isSome(i.range) then
        range := Inst.instExp(Util.getOption(i.range), outScope, context, info);
      else
        // Use an empty expression to indicate that the range is missing and
        // needs to be deduced during typing.
        range := Expression.EMPTY(Type.UNKNOWN());
      end if;

      // If the range is a cref, use it as the iterator type to allow lookup in
      // the iterator.
      ty := match range
        case Expression.CREF(cref = ComponentRef.CREF())
          guard InstNode.isComponent(ComponentRef.node(range.cref))
          then Type.COMPLEX(InstNode.identityCell(Component.classInstance(
          InstNode.component(ComponentRef.node(range.cref)))), ComplexType.CLASS());
        else Type.UNKNOWN();
      end match;

      (outScope, iter) := Inst.addIteratorToScope(i.name, outScope, info, ty);
      outIters := (iter, range) :: outIters;
    end for;
  end instIterators;

  function typeArrayConstructor
    input output NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
          output Type ty;
          output Variability variability;
          output Purity purity;
  protected
    Expression arg, range;
    Type iter_ty;
    Variability iter_var, exp_var;
    Purity iter_pur, exp_pur;
    InstNode iter;
    list<Dimension> dims = {};
    list<tuple<InstNode, Expression>> iters = {};
    InstContext.Type next_context;
    Boolean is_structural, has_iterator;
  algorithm
    (call, ty, variability, purity) := match call
      case UNTYPED_ARRAY_CONSTRUCTOR()
        algorithm
          variability := Variability.CONSTANT;
          purity := Purity.PURE;
          // The size of the expression must be known unless we're in a function
          // or a script, where the range is only evaluated when the call is.
          is_structural := not (InstContext.inFunction(context) or InstContext.inScripting(context));
          next_context := InstContext.set(context, NFInstContext.SUBEXPRESSION);

          for i in listReverse(call.iters) loop
            (iter, range) := i;

            if Expression.isEmpty(range) then
              range := Typing.deduceIterationRangeExp(Expression.CALL(call), iter, info);
            end if;

            (range, iter_ty, iter_var, iter_pur) := Typing.typeIterator(iter, range, next_context, is_structural);

            // Don't try to evaluate the range if it contains an iterator.
            has_iterator := iter_pur == Purity.IMPURE and Expression.contains(range, Expression.isIterator);

            // ranges over resizable sizes stay symbolic
            if is_structural and not has_iterator and not Expression.contains(range, Expression.isResizableCref) then
              if InstContext.inRelaxed(context) then
                range := Ceval.tryEvalExp(range, Ceval.EvalTarget.new(info, NFInstContext.ITERATION_RANGE));
              else
                range := Ceval.evalExp(range, Ceval.EvalTarget.new(info, NFInstContext.ITERATION_RANGE));
              end if;
              iter_ty := Expression.typeOf(range);
            end if;

            dims := List.append_reverse(Type.arrayDims(iter_ty), dims);
            variability := Prefixes.variabilityMax(variability, iter_var);
            purity := Prefixes.purityMin(purity, iter_pur);
            iters := (iter, range) :: iters;
          end for;

          dims := listReverseInPlace(dims);

          // InstContext.FOR is used here as a marker that this expression may contain iterators.
          next_context := InstContext.set(next_context, NFInstContext.FOR);
          (arg, ty, exp_var, exp_pur) := Typing.typeExp(call.exp, next_context, info);
          variability := Prefixes.variabilityMax(variability, exp_var);
          purity := Prefixes.purityMin(purity, exp_pur);
          ty := Type.liftArrayLeftList(ty, dims);
        then
          (TYPED_ARRAY_CONSTRUCTOR(ty, variability, purity, arg, iters), ty, variability, purity);

      else
        algorithm
          Error.terminate(getInstanceName() + " got invalid function call expression", sourceInfo());
        then
          fail();
    end match;
  end typeArrayConstructor;

  function typeReduction
    input output NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
          output Type ty;
          output Variability variability;
          output Purity purity;
  protected
    Expression range, arg;
    InstNode iter;
    Variability iter_var, exp_var;
    Purity iter_pur, exp_pur;
    list<tuple<InstNode, Expression>> iters = {};
    InstContext.Type next_context;
    Function fn;
  algorithm
    (call, ty, variability, purity) := match call
      case UNTYPED_REDUCTION()
        algorithm
          variability := Variability.CONSTANT;
          purity := Purity.PURE;
          next_context := InstContext.set(context, NFInstContext.SUBEXPRESSION);

          for i in listReverse(call.iters) loop
            (iter, range) := i;

            if Expression.isEmpty(range) then
              range := Typing.deduceIterationRangeExp(Expression.CALL(call), iter, info);
            end if;

            (range, _, iter_var, iter_pur) := Typing.typeIterator(iter, range, context, structural = false);
            variability := Variability.variabilityMax(variability, iter_var);
            purity := Variability.purityMin(purity, iter_pur);
            iters := (iter, range) :: iters;
          end for;

          // InstContext.FOR is used here as a marker that this expression may contain iterators.
          next_context := InstContext.set(next_context, NFInstContext.FOR);
          (arg, ty, exp_var, exp_pur) := Typing.typeExp(call.exp, next_context, info);
          variability := Variability.variabilityMax(variability, exp_var);
          purity := Variability.purityMin(purity, exp_pur);
          {fn} := Function.typeRefCache(call.ref);
          TypeCheck.checkReductionType(ty, Function.name(fn), call.exp, context, info);
        then
          (makeTypedReduction(fn, ty, variability, purity, arg, iters, info), ty, variability, purity);

      else
        algorithm
          Error.terminate(getInstanceName() + " got invalid reduction call", sourceInfo());
        then
          fail();
    end match;
  end typeReduction;

public
  function makeTypedReduction
    input Function fn;
    input Type ty;
    input Variability var;
    input Purity purity;
    input Expression arg;
    input list<tuple<InstNode, Expression>> iters;
    input SourceInfo info;
    output Call call;
  protected
    String fold_id, res_id;
    Option<Expression> default_exp, fold_exp;
    tuple<Option<Expression>, String, String> fold_tuple;
  algorithm
    fold_id := Util.getTempVariableIndex();
    res_id := Util.getTempVariableIndex();
    default_exp := reductionDefaultValue(fn, ty);
    fold_exp := reductionFoldExpression(fn, ty, var, purity, fold_id, res_id, info);
    fold_tuple := (fold_exp, fold_id, res_id);

    call := TYPED_REDUCTION(fn, ty, var, purity, arg, iters, default_exp, fold_tuple);
  end makeTypedReduction;

protected
  function reductionDefaultValue
    input Function fn;
    input Type ty;
    output Option<Expression> defaultValue;
  algorithm
    if Type.isArray(ty) then
      // only sum allows array elements, an empty sum of arrays is an array of zeros
      defaultValue := if Type.hasKnownSize(ty) and AbsynUtil.pathFirstIdent(Function.name(fn)) == "sum"
        then SOME(Expression.makeZero(ty)) else NONE();
    else
      defaultValue := match AbsynUtil.pathFirstIdent(Function.name(fn))
        case "sum" then SOME(Expression.makeZero(ty));
        case "product" then SOME(Expression.makeOne(ty));
        case "min" then SOME(Expression.makeMaxValue(ty));
        case "max" then SOME(Expression.makeMinValue(ty));
        else
          algorithm
            Error.addSourceMessage(Error.INTERNAL_ERROR,
              {getInstanceName() + " got unknown reduction name " + AbsynUtil.pathFirstIdent(Function.name(fn))},
              sourceInfo());
          then
            fail();
      end match;
    end if;
  end reductionDefaultValue;

  function reductionFoldExpression
    input Function reductionFn;
    input Type reductionType;
    input Variability reductionVar;
    input Purity reductionPurity;
    input String foldId;
    input String resultId;
    input SourceInfo info;
    output Option<Expression> foldExp;
  protected
    InstNode op_node;
    Function fn;
  algorithm
    if Type.isComplex(reductionType) then
      foldExp := match AbsynUtil.pathFirstIdent(Function.name(reductionFn))
        case "sum"
          algorithm
            op_node := Type.complexNode(reductionType);
            op_node := Class.lookupElement("'+'", InstNode.getClass(op_node));
            Function.instFunctionNode(op_node, NFInstContext.NO_CONTEXT, info);
            {fn} := Function.typeNodeCache(op_node);
          then
            SOME(Expression.CALL(makeTypedCall(fn,
              {reductionFoldIterator(resultId, reductionType),
               reductionFoldIterator(foldId, reductionType)}, reductionVar, reductionPurity)));

        else NONE();
      end match;
    else
      foldExp := match AbsynUtil.pathFirstIdent(Function.name(reductionFn))
        case "sum"
          then SOME(Expression.BINARY(
            reductionFoldIterator(resultId, reductionType),
            Operator.makeAdd(reductionType),
            reductionFoldIterator(foldId, reductionType)));

        case "product"
          then SOME(Expression.BINARY(
            reductionFoldIterator(resultId, reductionType),
            Operator.makeMul(reductionType),
            reductionFoldIterator(foldId, reductionType)));

        case "$array" then NONE();
        case "array" then NONE();
        case "list" then NONE();
        case "listReverse" then NONE();

        else
          SOME(Expression.CALL(makeTypedCall(reductionFn,
            {reductionFoldIterator(foldId, reductionType),
             reductionFoldIterator(resultId, reductionType)},
            reductionVar, reductionPurity, reductionType)));

      end match;
    end if;
  end reductionFoldExpression;

  function reductionFoldIterator
    input String name;
    input Type ty;
    output Expression iterExp;
  algorithm
    iterExp := Expression.CREF(ty, ComponentRef.makeIterator(InstNode.NAME_NODE(name), ty));
  end reductionFoldIterator;

  function typeArgs
    input output NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
  algorithm
    call := match call
      local
        Expression arg;
        Type arg_ty;
        Variability arg_var;
        Purity arg_pur;
        list<TypedArg> typed_args, typed_nargs;
        String name;
        InstContext.Type next_context;

      case UNTYPED_CALL()
        algorithm
          typed_args := {};
          next_context := InstContext.set(context, NFInstContext.SUBEXPRESSION);

          for arg in call.arguments loop
            (arg, arg_ty, arg_var, arg_pur) := Typing.typeExp(arg, next_context, info);
            typed_args := TypedArg.TYPED_ARG(NONE(), arg, arg_ty, arg_var, arg_pur) :: typed_args;
          end for;

          typed_args := listReverse(typed_args);

          typed_nargs := {};
          for narg in call.named_args loop
            (name, arg) := narg;
            (arg, arg_ty, arg_var, arg_pur) := Typing.typeExp(arg, next_context, info);
            typed_nargs := TypedArg.TYPED_ARG(SOME(name), arg, arg_ty, arg_var, arg_pur) :: typed_nargs;
          end for;

          typed_nargs := listReverse(typed_nargs);
        then
          ARG_TYPED_CALL(call.ref, typed_args, typed_nargs);
    end match;
  end typeArgs;

  function checkMatchingFunctions
    input NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
    input Boolean vectorize = true;
    output MatchedFunction matchedFunc;
  protected
    list<MatchedFunction> matchedFunctions, exactMatches;
    Function func;
    list<Function> allfuncs;
    InstNode fn_node;
    Integer numerr = Error.getNumErrorMessages();
  algorithm
    ErrorExt.setCheckpoint("NFCall:checkMatchingFunctions");

    matchedFunctions := match call
      case ARG_TYPED_CALL(ref = ComponentRef.CREF())
        algorithm
          fn_node := ComponentRef.node(call.ref);
          allfuncs := Function.getCachedFuncs(fn_node);

          if listLength(allfuncs) > 1 then
            allfuncs := list(fn for fn guard not Function.isDefaultRecordConstructor(fn) in allfuncs);
          end if;
        then
          Function.matchFunctions(allfuncs, call.positional_args, call.named_args, context, info, vectorize,
            callPrefix = ComponentRef.stripGeneratedInnerScope(ComponentRef.stripClassScope(ComponentRef.rest(call.ref))));
    end match;

    if listEmpty(matchedFunctions) then
      // Don't show error messages for overloaded functions, it leaks
      // implementation details and usually doesn't provide any more info than
      // what the "no match found" error gives anyway.
      if listLength(allfuncs) > 1 then
        ErrorExt.rollBack("NFCall:checkMatchingFunctions");
        Error.addSourceMessage(Error.NO_MATCHING_FUNCTION_FOUND_NFINST,
            {typedString(call), Function.candidateFuncListString(allfuncs)}, info);

      // Only show the error message for no matching functions if no other error
      // was shown.
      // functions that for some reason failed to match without giving any error.
      elseif numerr == Error.getNumErrorMessages() then
        ErrorExt.rollBack("NFCall:checkMatchingFunctions");
        Error.addSourceMessage(Error.NO_MATCHING_FUNCTION_FOUND_NFINST,
            {typedString(call), Function.candidateFuncListString(allfuncs)}, info);
      else
        ErrorExt.delCheckpoint("NFCall:checkMatchingFunctions");
      end if;

      fail();
    end if;

    // If we have at least one matching function then we discard all error messages
    // about matching. We have one matching func if we reach here.
    ErrorExt.rollBack("NFCall:checkMatchingFunctions");

    if listLength(matchedFunctions) > 1 then
      exactMatches := MatchedFunction.getExactMatches(matchedFunctions);

      if listEmpty(exactMatches) then
        // A match with type conversion is preferred over a vectorized match.
        exactMatches := list(mf for mf guard not MatchedFunction.isVectorized(mf) in matchedFunctions);
      end if;

      if listEmpty(exactMatches) then
        exactMatches := MatchedFunction.getExactVectorizedMatches(matchedFunctions);
      end if;

      if listLength(exactMatches) <> 1 then
        Error.addSourceMessage(Error.AMBIGUOUS_MATCHING_FUNCTIONS_NFINST,
          {typedString(call), Function.candidateFuncListString(list(mfn.func for mfn in matchedFunctions))}, info);
          fail();
      end if;

      matchedFunc := listHead(exactMatches);
    else
      matchedFunc := listHead(matchedFunctions);
    end if;

    // Overwrite the actual function name with the overload name for builtin functions.
    if Function.isBuiltin(matchedFunc.func) then
      func := matchedFunc.func;
      func.path := Function.nameConsiderBuiltin(func);
      matchedFunc.func := func;
    end if;
  end checkMatchingFunctions;

  function iteratorToDAE
    input tuple<InstNode, Expression> iter;
    output DAE.ReductionIterator diter;
  protected
    InstNode iter_node;
    Expression iter_range;
  algorithm
    (iter_node, iter_range) := iter;
    diter := DAE.REDUCTIONITER(InstNode.name(iter_node), Expression.toDAE(iter_range), NONE(),
      Type.toDAE(InstNode.getType(iter_node)));
  end iteratorToDAE;

  function vectorizeCall
    input NFCall base_call;
    input FunctionMatchKind mk;
    input InstContext.Type context;
    input SourceInfo info;
    output NFCall vectorized_call;
  protected
    Type ty, vect_ty;
    Expression exp;
    list<tuple<InstNode, Expression>> iters;
    InstNode iter;
    Integer i;
    list<Expression> call_args, vect_args;
    Subscript sub;
  algorithm
    vectorized_call := match (base_call, mk)
      case (TYPED_CALL(arguments = call_args), FunctionMatchKind.VECTORIZED())
        algorithm
          iters := {};
          i := 1;
          vect_args := list(listGet(call_args, idx) for idx in mk.vectorizedArgs);

          for dim in mk.vectDims loop
            Error.assertion(Dimension.isKnown(dim, allowExp = true), getInstanceName() +
              " got unknown dimension for vectorized call", info);

            // Create the range on which we will iterate to vectorize.
            ty := Type.ARRAY(Type.INTEGER(), {dim});
            exp := Dimension.sizeExp(dim);

            if InstContext.inFunction(context) then
              exp := checkVectorizedSize(exp, dim, vect_args, i, base_call, context, info);
            end if;

            exp := Expression.RANGE(ty, Expression.INTEGER(1), NONE(), exp);

            // Create the iterator.
            iter := InstNode.newUniqueIterator(info);
            iters := (iter, exp) :: iters;

            // Now that iterator is ready apply it, as a subscript, to each argument that is supposed to be vectorized
            // Make a cref expression from the iterator
            exp := Expression.CREF(Type.INTEGER(), ComponentRef.makeIterator(iter, Type.INTEGER()));
            sub := Subscript.INDEX(exp);

            call_args := List.mapIndices(call_args, mk.vectorizedArgs,
              function Expression.applySubscript(subscript = sub, restSubscripts = {}, applyToScope = false));

            i := i + 1;
          end for;

          vect_ty := Type.liftArrayLeftList(base_call.ty, mk.vectDims);
          base_call.arguments := call_args;

          exp := if Function.isDefaultRecordConstructor(base_call.fn) then
            toRecordExpression(base_call, base_call.ty) else Inline.inlineCallExp(Expression.CALL(base_call));
        then
          TYPED_ARRAY_CONSTRUCTOR(vect_ty, base_call.var, base_call.purity, exp, iters);

      else
        algorithm
          Error.addInternalError(getInstanceName() + " got unknown call", info);
        then
          fail();

     end match;
  end vectorizeCall;

  function checkVectorizedSize
    "Moving the iterators of a vectorized call into the operands of element-wise
     operations removes the check that the operands have the same size, so the
     end of the range is checked against the sizes of the operands instead."
    input Expression rangeEnd;
    input Dimension rangeDim;
    input list<Expression> args;
    input Integer index;
    input NFCall call;
    input InstContext.Type context;
    input SourceInfo info;
    output Expression outRangeEnd = rangeEnd;
  protected
    list<tuple<Expression, Integer>> operands = {};
    list<Expression> checked_sizes;
    Expression e, size_exp;
    Integer i;
  algorithm
    if listLength(args) > 1 then
      operands := list((arg, index) for arg in args);
    end if;

    for arg in args loop
      operands := collectOperands(arg, index, operands);
    end for;

    checked_sizes := {SimplifyExp.simplify(rangeEnd)};

    for operand in listReverse(operands) loop
      (e, i) := operand;

      if not Dimension.isEqualKnown(Type.nthDimension(Expression.typeOf(e), i), rangeDim) then
        size_exp := SimplifyExp.simplify(Expression.SIZE(e, SOME(Expression.INTEGER(i))));

        if not List.any(checked_sizes, function Expression.isEqual(exp2 = size_exp)) then
          outRangeEnd := makeCheckedSize(outRangeEnd, size_exp,
            Error.infoStr(info) + " Dimension " + String(index) + " of " + toString(call),
            typedFunction(call), context, info);
          checked_sizes := size_exp :: checked_sizes;
        end if;
      end if;
    end for;
  end checkVectorizedSize;

  function collectOperands
    "Adds the operands of the element-wise operations in exp that
     Expression.applySubscript moves subscripts into, with the index of their
     dimension that dimension index of exp comes from."
    input Expression exp;
    input Integer index;
    input output list<tuple<Expression, Integer>> operands;
  protected
    import NFOperator.Op;
  algorithm
    operands := match exp
      local
        Expression e1, e2;
        Operator op;
        Boolean sub1, sub2;
        list<Expression> args;

      case Expression.BINARY(exp1 = e1, operator = op, exp2 = e2)
        algorithm
          if op.op == Op.MATRIX_PRODUCT or op.op == Op.MUL_MATRIX_VECTOR or op.op == Op.MUL_VECTOR_MATRIX then
            if index == 1 and Type.dimensionCount(Expression.typeOf(e1)) == 2 then
              operands := collectOperands(e1, 1, operands);
            elseif Type.dimensionCount(Expression.typeOf(e2)) == 2 then
              operands := collectOperands(e2, 2, operands);
            end if;
          else
            (sub1, sub2) := Expression.subscriptedOperands(op);

            if sub1 and sub2 then
              operands := (e1, index) :: (e2, index) :: operands;
            end if;

            if sub1 then
              operands := collectOperands(e1, index, operands);
            end if;

            if sub2 then
              operands := collectOperands(e2, index, operands);
            end if;
          end if;
        then
          operands;

      case Expression.MULTARY()
        guard Type.isArray(exp.operator.ty) and
              (exp.operator.op == Op.ADD or exp.operator.op == Op.ADD_EW or exp.operator.op == Op.MUL_EW)
        algorithm
          args := listAppend(exp.arguments, exp.inv_arguments);

          if not List.any(args, Expression.isScalar) then
            for arg in args loop
              operands := collectOperands(arg, index, (arg, index) :: operands);
            end for;
          end if;
        then
          operands;

      case Expression.UNARY() then collectOperands(exp.exp, index, operands);
      case Expression.CAST() then collectOperands(exp.exp, index, operands);
      else operands;
    end match;
  end collectOperands;

  function makeCheckedSize
    input Expression size;
    input Expression otherSize;
    input String description;
    input Function fn "The vectorized function, to find the top scope.";
    input InstContext.Type context;
    input SourceInfo info;
    output Expression checkedSize;
  protected
    ComponentRef fn_ref;
  algorithm
    fn_ref := Lookup.lookupFunctionNameSilent(
      Absyn.CREF_QUAL("OpenModelica", {}, Absyn.CREF_QUAL("Internal", {}, Absyn.CREF_IDENT("checkedSize", {}))),
      InstNode.topScope(Function.instance(fn)), context);
    fn_ref := Function.instFunctionRef(fn_ref, context, info);
    checkedSize := Expression.CALL(UNTYPED_CALL(fn_ref, {size, otherSize, Expression.STRING(description)}, {}));
    checkedSize := Typing.typeExp(checkedSize, context, info);
  end makeCheckedSize;

  function bindUnsubscriptedArguments
    "A vectorized call moves its iterators into its arguments. A part of an
     argument that cannot take the subscript, e.g. g(x) in abs(g(x)[i]), would
     be evaluated for each element; it is bound with a let expression instead,
     so that it is evaluated one time."
    input Expression exp;
    input SourceInfo info;
    output Expression outExp = exp;
  protected
    list<InstNode> iters;
    list<tuple<InstNode, Expression>> ctor_iters, lets = {};
    list<Expression> remaining;
    InstNode node;
    Type ty;
    Expression body, e, cref_exp;
  algorithm
    () := match exp
      case Expression.CALL(call = TYPED_ARRAY_CONSTRUCTOR(exp = body, iters = ctor_iters))
        algorithm
          iters := list(Util.tuple21(i) for i in ctor_iters);
          remaining := listReverse(collectUnsubscripted(body, iters, {}, {}));

          while not listEmpty(remaining) loop
            e :: remaining := remaining;

            if not Expression.isCref(e) then
              ty := Expression.typeOf(e);
              node := InstNode.newIterator("$let" + String(System.tmpTickIndex(Global.iteratorIndex)), ty, info);
              cref_exp := Expression.fromCref(ComponentRef.makeIterator(node, ty));
              outExp := Expression.map(outExp, function replaceEqualExp(target = e, replacement = cref_exp));
              remaining := list(Expression.map(r, function replaceEqualExp(target = e, replacement = cref_exp)) for r in remaining);
              lets := (node, e) :: lets;
            end if;
          end while;

          // A later binding can use an earlier one, so the first one is outermost.
          for l in lets loop
            (node, e) := l;
            outExp := Expression.LET(node, e, outExp);
          end for;
        then
          ();

      else ();
    end match;
  end bindUnsubscriptedArguments;

  function collectUnsubscripted
    "Collects the parts of exp that cannot take the subscripts of the iterators
     iters. A part in a branch of an if-expression is not collected, since it
     is evaluated only if the branch is selected."
    input Expression exp;
    input list<InstNode> iters;
    input list<InstNode> innerNodes "Iterators and lets bound inside the argument.";
    input output list<Expression> bound;
  protected
    Expression e;
    list<tuple<InstNode, Expression>> exp_iters;
  algorithm
    () := match exp
      case Expression.SUBSCRIPTED_EXP(exp = e)
        guard isUnsubscripted(e, exp.subscripts, iters, innerNodes)
        algorithm
          if not List.any(bound, function Expression.isEqual(exp2 = e)) then
            bound := e :: bound;
          end if;
        then
          ();

      case Expression.IF()
        algorithm
          bound := collectUnsubscripted(exp.condition, iters, innerNodes, bound);
        then
          ();

      case Expression.LET()
        algorithm
          bound := collectUnsubscripted(exp.binding, iters, innerNodes, bound);
          bound := collectUnsubscripted(exp.body, iters, exp.node :: innerNodes, bound);
        then
          ();

      case Expression.CALL(call = TYPED_ARRAY_CONSTRUCTOR(exp = e, iters = exp_iters))
        algorithm
          bound := collectUnsubscriptedIters(e, exp_iters, iters, innerNodes, bound);
        then
          ();

      case Expression.CALL(call = TYPED_REDUCTION(exp = e, iters = exp_iters))
        algorithm
          bound := collectUnsubscriptedIters(e, exp_iters, iters, innerNodes, bound);
        then
          ();

      else
        algorithm
          (_, bound) := Expression.mapFoldShallow(exp,
            function collectUnsubscriptedShallow(iters = iters, innerNodes = innerNodes), bound);
        then
          ();
    end match;
  end collectUnsubscripted;

  function collectUnsubscriptedShallow
    input output Expression exp;
    input output list<Expression> bound;
    input list<InstNode> iters;
    input list<InstNode> innerNodes;
  algorithm
    bound := collectUnsubscripted(exp, iters, innerNodes, bound);
  end collectUnsubscriptedShallow;

  function collectUnsubscriptedIters
    input Expression exp;
    input list<tuple<InstNode, Expression>> expIters;
    input list<InstNode> iters;
    input list<InstNode> innerNodes;
    input output list<Expression> bound;
  algorithm
    for i in expIters loop
      bound := collectUnsubscripted(Util.tuple22(i), iters, innerNodes, bound);
    end for;

    bound := collectUnsubscripted(exp, iters,
      listAppend(list(Util.tuple21(i) for i in expIters), innerNodes), bound);
  end collectUnsubscriptedIters;

  function isUnsubscripted
    "Returns true if exp[subs] is a part that cannot take a subscript with one
     of the iterators iters, and exp can be evaluated outside the argument."
    input Expression exp;
    input list<Subscript> subs;
    input list<InstNode> iters;
    input list<InstNode> innerNodes;
    output Boolean res;
  algorithm
    if not Subscript.listContainsExp(subs, function isIteratorCrefOf(iters = iters)) then
      res := false;
    elseif Expression.isLiteral(exp) or Expression.isCref(exp) or Expression.isCallNamed(exp, "fill") then
      res := false;
    else
      res := not (List.any(iters, function Expression.containsIterator(exp = exp)) or
                  List.any(innerNodes, function Expression.containsIterator(exp = exp)));
    end if;
  end isUnsubscripted;

  function isIteratorCrefOf
    input Expression exp;
    input list<InstNode> iters;
    output Boolean res;
  algorithm
    res := match exp
      case Expression.CREF(cref = ComponentRef.CREF())
        then List.any(iters, function InstNode.refEqual(node2 = ComponentRef.node(exp.cref)));
      else false;
    end match;
  end isIteratorCrefOf;

  function replaceEqualExp
    input output Expression exp;
    input Expression target;
    input Expression replacement;
  algorithm
    if Expression.isEqual(exp, target) then
      exp := replacement;
    end if;
  end replaceEqualExp;

  function isVectorized
    input NFCall call;
    output Boolean vectorized;
  algorithm
    vectorized := match call
      // A call is considered to be vectorized if the first iterator has a name
      // beginning with $.
      case TYPED_ARRAY_CONSTRUCTOR(exp = Expression.CALL())
        then stringGet(InstNode.name(Util.tuple21(listHead(call.iters))), 1) == 36; /* $ */
      else false;
    end match;
  end isVectorized;

  function devectorizeCall
    "Transforms a vectorized call into a non-vectorized one. This function is
     used as a helper to output valid flat Modelica, and should probably not
     be used where e.g. correct types are required."
    input NFCall call;
    output Expression result;
  protected
    Expression exp, iter_exp;
    list<tuple<InstNode, Expression>> iters;
    InstNode iter_node;
  algorithm
    TYPED_ARRAY_CONSTRUCTOR(exp = exp, iters = iters) := call;

    for i in iters loop
      (iter_node, iter_exp) := i;
      exp := Expression.replaceIterator(exp, iter_node, iter_exp);
    end for;

    result := SimplifyExp.simplify(exp);
  end devectorizeCall;

  function evaluateCallType
    "Replaces references to inputs in a call's return type with the call's
     arguments, in order to determine e.g. the sizes of output arrays."
    input output Type ty;
    input Function fn;
    input list<Expression> args;
    input Integer outputIndex = 1;
    input output ParameterTree ptree = ParameterTree.EMPTY();
  protected
    list<Dimension> dims;
    list<Type> tys;
    Binding binding;
    Expression binding_exp;
    Type t;
    Integer output_index;
  algorithm
    ty := match ty
      case Type.ARRAY()
        algorithm
          (dims, ptree) := List.mapFold(ty.dimensions, function evaluateCallTypeDim(fn = fn, args = args), ptree);
          ty.dimensions := dims;
        then
          ty;

      case Type.TUPLE()
        algorithm
          tys := {};
          output_index := 1;

          for t in ty.types loop
            (t, ptree) := evaluateCallType(t, fn, args, output_index, ptree);
            tys := t :: tys;
            output_index := output_index + 1;
          end for;

          ty.types := listReverseInPlace(tys);
        then
          ty;

      // A normal record output
      case Type.COMPLEX()
        guard Type.isRecord(ty) and not Function.isNonDefaultRecordConstructor(fn)
        algorithm
          binding := Component.getBinding(InstNode.component(InstNode.fromHandle(listGet(fn.outputs, outputIndex))));

          if Binding.isBound(binding) then
            // If the output has a binding, replace inputs in it and update the type of the output.
            binding_exp := Binding.getExp(binding);
            ptree := buildParameterTree(fn, args, ptree);
            binding_exp := Expression.map(binding_exp, function evaluateCallTypeDimExp(ptree = ptree));
            t := Expression.typeOf(binding_exp);
          else
            t := ty;
          end if;
        then
          t;

      else ty;
    end match;
  end evaluateCallType;

  function checkInputSizes
    "Checks the sizes of inputs that depend on the arguments, such as x[n] or
     x[:, size(x, 1)]. They are not known when the function is matched."
    input Function fn;
    input list<Expression> args;
    input SourceInfo info;
  protected
    ParameterTree ptree = ParameterTree.EMPTY();
    Expression arg;
    list<Expression> rest_args = args;
    Type input_ty, arg_ty;
    list<Dimension> dims, arg_dims;
    Integer index = 0;
  algorithm
    for i in fn.inputs loop
      arg :: rest_args := rest_args;
      index := index + 1;
      input_ty := InstNode.getType(i);
      dims := Type.arrayDims(input_ty);

      if List.any(dims, isExpDim) then
        ptree := buildParameterTree(fn, args, ptree);
        dims := list(inputSize(d, ptree) for d in dims);
        arg_ty := Expression.typeOf(arg);
        arg_dims := Type.arrayDims(arg_ty);

        if listLength(dims) == listLength(arg_dims) and not List.any(arg_dims, Dimension.isResizable) and
           not List.isEqualOnTrue(dims, arg_dims, Dimension.isEqual) then
          Error.addSourceMessageAndFail(Error.ARG_TYPE_MISMATCH,
            {intString(index), AbsynUtil.pathString(fn.path), InstNode.name(i),
             Expression.toString(arg), Type.toString(arg_ty),
             Type.toString(Type.liftArrayLeftList(Type.arrayElementType(input_ty), dims))}, info);
        end if;
      end if;
    end for;
  end checkInputSizes;

  function isExpDim
    input Dimension dim;
    output Boolean res;
  algorithm
    res := match dim
      case Dimension.EXP() then true;
      else false;
    end match;
  end isExpDim;

  function inputSize
    "The size of an input, or unknown if it depends on more than literals and
     known sizes. Parameters are not evaluated, to keep them changeable."
    input output Dimension dim;
    input ParameterTree ptree;
  protected
    Expression exp;
  algorithm
    dim := match dim
      case Dimension.EXP()
        algorithm
          exp := SimplifyExp.simplify(Expression.map(dim.exp, function evaluateCallTypeDimExp(ptree = ptree)));
        then
          if Expression.isInteger(exp) then Dimension.fromInteger(Expression.toInteger(exp)) else Dimension.UNKNOWN();

      else dim;
    end match;
  end inputSize;

  function isFunctionDim
    "True if the dimension refers to an input or a local variable of a function."
    input Dimension dim;
    output Boolean res;
  algorithm
    res := match dim
      case Dimension.EXP() then Expression.contains(dim.exp, function isFunctionVariable(name = ""));
      else false;
    end match;
  end isFunctionDim;

  function addLocalVariables
    "Adds the bindings of the local variables that the expression uses."
    input Expression exp;
    input Function fn;
    input output ParameterTree ptree;
  protected
    String name;
    Binding binding;
    Expression binding_exp;
  algorithm
    for l in fn.locals loop
      name := InstNode.name(l);

      if isNone(ParameterTree.getOpt(ptree, name)) and Expression.contains(exp, function isFunctionVariable(name = name)) then
        // Avoid endless recursion if the binding depends on the variable itself.
        ptree := ParameterTree.add(ptree, name, Expression.EMPTY(InstNode.getType(l)));
        Typing.typeComponentBinding(l, NFInstContext.FUNCTION);
        binding := Component.getBinding(InstNode.component(l));

        if Binding.isTyped(binding) then
          binding_exp := Binding.getExp(binding);
          ptree := addLocalVariables(binding_exp, fn, ptree);
          binding_exp := Expression.map(binding_exp, function evaluateCallTypeDimExp(ptree = ptree));
          ptree := ParameterTree.add(ptree, name, binding_exp, ParameterTree.addConflictReplace);
        end if;
      end if;
    end for;
  end addLocalVariables;

  function isFunctionVariable
    "True for a reference to a variable that is declared in a function, and that
     has the given name if it isn't empty. The nodes of a redeclared record field
     aren't the ones of the function, so they can't be compared."
    input Expression exp;
    input String name;
    output Boolean res;
  protected
    InstNode node;
  algorithm
    res := match exp
      case Expression.CREF(cref = ComponentRef.CREF())
        algorithm
          node := ComponentRef.node(ComponentRef.last(exp.cref));
        then
          InstNode.isComponent(node) and
          Restriction.isFunction(InstNode.restriction(InstNode.explicitParent(node))) and
          (stringEmpty(name) or InstNode.name(node) == name);

      else false;
    end match;
  end isFunctionVariable;

  function evaluateCallTypeDim
    input output Dimension dim;
    input Function fn;
    input list<Expression> args;
    input output ParameterTree ptree;
  algorithm
    dim := match dim
      local
        Expression exp;
        Dimension new_dim;

      case Dimension.EXP()
        algorithm
          ptree := buildParameterTree(fn, args, ptree);
          exp := Expression.map(dim.exp, function evaluateCallTypeDimExp(ptree = ptree));
          // size(x, i) of a resizable dimension is its expression (e.g. N), the
          // dimension of the output stays resizable instead of being evaluated
          exp := Expression.map(exp, resizableSizeExp);

          if Expression.contains(exp, Expression.isResizableCref) then
            new_dim := Dimension.fromExp(SimplifyExp.simplify(exp), Variability.NON_STRUCTURAL_PARAMETER);
          else
            ErrorExt.setCheckpoint(getInstanceName());
            try
              Structural.markExp(exp);
              exp := Ceval.evalExp(exp);
            else
            end try;
            ErrorExt.rollBack(getInstanceName());
            new_dim := Dimension.fromExp(exp, Variability.CONSTANT);
          end if;

          if Expression.contains(exp, function isNonInputCref(fn = fn)) then
            new_dim := Dimension.UNKNOWN();
          end if;
        then
          new_dim;

      else dim;
    end match;
  end evaluateCallTypeDim;

  function isNonInputCref
    "Returns true if exp is a reference to a local variable or an output of fn,
     which cannot be replaced with an argument of the call."
    input Expression exp;
    input Function fn;
    output Boolean res;
  protected
    InstNode node;
  algorithm
    res := match exp
      case Expression.CREF(cref = ComponentRef.CREF())
        algorithm
          node := ComponentRef.node(listHead(ComponentRef.toListReverse(exp.cref)));
        then
          List.any(fn.locals, function InstNode.refEqual(node2 = node)) or
          List.any(list(InstNode.fromHandle(o) for o in fn.outputs), function InstNode.refEqual(node2 = node));

      else false;
    end match;
  end isNonInputCref;

  function resizableSizeExp
    "size(x, i) -> the expression of dimension i of x if it is resizable"
    input Expression exp;
    output Expression outExp = exp;
  protected
    Integer i;
    Dimension d;
  algorithm
    () := match exp
      case Expression.SIZE(dimIndex = SOME(Expression.INTEGER(i))) algorithm
        try
          d := Type.nthDimension(Expression.typeOf(exp.exp), i);
          if Dimension.isResizable(d) then
            outExp := Dimension.sizeExp(d);
          end if;
        else
        end try;
      then ();
      else ();
    end match;
  end resizableSizeExp;

  function buildParameterTree
    input Function fn;
    input list<Expression> args;
    input output ParameterTree ptree;
  protected
    Expression arg;
    list<Expression> rest_args = args;
  algorithm
    if not ParameterTree.isEmpty(ptree) then
      return;
    end if;

    for i in fn.inputs loop
      arg :: rest_args := rest_args;
      ptree := ParameterTree.add(ptree, InstNode.name(i), arg);
    end for;

    // TODO: Add local variable bindings.
  end buildParameterTree;

  function evaluateCallTypeDimExp
    input Expression exp;
    input ParameterTree ptree;
    output Expression outExp;
  protected
    list<ComponentRef> cref_parts;
    ComponentRef cref;
    Option<Expression> oexp;
  algorithm
    outExp := match exp
      case Expression.CREF(cref = ComponentRef.CREF())
        algorithm
          cref :: cref_parts := ComponentRef.toListReverse(exp.cref);
          oexp := ParameterTree.getOpt(ptree, ComponentRef.nodeName(cref));

          if isSome(oexp) then
            SOME(outExp) := oexp;
            outExp := Expression.applySubscripts(ComponentRef.getSubscripts(cref), outExp);

            for cr in cref_parts loop
              outExp := Expression.recordElement(ComponentRef.nodeName(cr), outExp);
              outExp := Expression.applySubscripts(ComponentRef.getSubscripts(cr), outExp);
            end for;
          else
            outExp := exp;
          end if;
        then
          outExp;

      else exp;
    end match;
  end evaluateCallTypeDimExp;

  function resolvePolymorphicReturnType
    "Resolves a polymorphic type to the actual type based on the inputs of a function."
    input Function fn;
    input list<TypedArg> args;
    input Type ty;
    output Type outType;
  protected
    String name;
    Type input_ty;
    TypedArg arg;
    list<TypedArg> rest_args = args;
  algorithm
    outType := match ty
      case Type.POLYMORPHIC(name = name)
        algorithm
          // Go through the inputs until we find one with the same polymorphic
          // type as the one we're looking for.
          for i in fn.inputs loop
            arg :: rest_args := rest_args;
            input_ty := InstNode.getType(i);

            if Type.isPolymorphicNamed(Type.arrayElementType(input_ty), name) then
              // Replace the type with the corresponding argument type, but
              // remove as many dimensions from it as the input has.
              //   For example: T[:] and Real[2, 3] gives T = Real[3]
              outType := Type.unliftArrayN(Type.dimensionCount(input_ty), arg.ty);
              return;
            end if;
          end for;

          // If no input with the same type could be found and the result type
          // is __Scalar, try to find some input with the type __Array and
          // assume they have the same element type.
          if name == "__Scalar" then
            outType := resolvePolymorphicReturnType(fn, args, Type.POLYMORPHIC("__Array"));
            outType := Type.arrayElementType(outType);
            return;
          end if;
        then
          fail();

      case Type.ARRAY(elementType = Type.POLYMORPHIC())
        algorithm
          // For an array of polymorphic types, only resolve the polymorphic
          // type itself and keep the dimensions.
          ty.elementType := resolvePolymorphicReturnType(fn, args, ty.elementType);
        then
          ty;

      else ty;
    end match;
  end resolvePolymorphicReturnType;

annotation(__OpenModelica_Interface="nf_frontend");
end NFCall;

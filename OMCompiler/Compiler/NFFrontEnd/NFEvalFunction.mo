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

encapsulated package NFEvalFunction

import Binding = NFBinding;
import Call = NFCall;
import Class = NFClass;
import Component = NFComponent;
import ComponentRef = NFComponentRef;
import Dimension = NFDimension;
import Expression = NFExpression;
import NFCeval.EvalTarget;
import NFClassTree.ClassTree;
import NFFunction.Function;
import NFInstNode.InstNode;
import NFInstNode.CachedData;
import NFInstNode.NodeHandle;
import Record = NFRecord;
import Restriction = NFRestriction;
import Sections = NFSections;
import Statement = NFStatement;
import Subscript = NFSubscript;
import Type = NFType;

protected
import Absyn;
import Array;
import Autoconf;
import Ceval = NFCeval;
import ComplexType = NFComplexType;
import DAE;
import ElementSource;
import ErrorExt;
import EvalFunctionExt = NFEvalFunctionExt;
import FFI;
import Flags;
import Global;
import InstContext = NFInstContext;
import MetaModelica.Dangerous.*;
import NFPrefixes.Variability;
import RangeIterator = NFRangeIterator;
import SCode;
import SCodeUtil;
import Settings;
import System;
import Testsuite;
import UnorderedMap;
import Util;

type FlowControl = enumeration(NEXT, BREAK, RETURN, ASSERTION);
type ArgumentMap = UnorderedMap<InstNode, Expression>;

constant InstContext.Type STATEMENT_CONTEXT = intBitOr(NFInstContext.FUNCTION, NFInstContext.ALGORITHM);
constant InstContext.Type IF_COND_CONTEXT = intBitOr(STATEMENT_CONTEXT, intBitOr(NFInstContext.IF, NFInstContext.CONDITION));

public
function evaluate
  input Function fn;
  input list<Expression> args;
  input EvalTarget target;
  output Expression result;
algorithm
  if Function.isExternal(fn) then
    result := evaluateExternal(fn, args, target);
  elseif Function.isPartialDerivative(fn) then
    // Partial derivatives of functions are differentiated by the backend, so
    // make sure we don't try to evaluate the non-differentiated function body.
    fail();
  else
    result := evaluateNormal(fn, args, target.context);
  end if;
end evaluate;

function evaluateNormal
  input Function fn;
  input list<Expression> args;
  input InstContext.Type context;
  output Expression result;
protected
  list<Statement> fn_body;
  ArgumentMap arg_map;
  Integer call_count, limit;
  Pointer<Integer> call_counter = fn.callCounter;
  FlowControl ctrl;
  InstContext.Type body_context;
algorithm
  // Functions contain a mutable call counter that's increased by one at the
  // start of each evaluation, and decreased by one when the evalution is
  // finished. This is used to limit the number of recursive functions calls.
  call_count := Pointer.access(call_counter) + 1;
  limit := Flags.getConfigInt(Flags.EVAL_RECURSION_LIMIT);

  if call_count > limit then
    Pointer.update(call_counter, 0);
    Error.addSourceMessage(Error.EVAL_RECURSION_LIMIT_REACHED,
      {String(limit), AbsynUtil.pathString(Function.name(fn))}, InstNode.info(InstNode.fromHandle(fn.node)));
    fail();
  end if;

  Pointer.update(call_counter, call_count);

  body_context := InstContext.clearScopeFlags(context);

  try
    fn_body := Function.getBody(fn);
    arg_map := createArgumentMap(fn.inputs, fn.outputs, fn.locals, args, mutableParams = true);
    // TODO: Also apply replacements to the replacements themselves, i.e. the
    //       bindings of the function parameters. But they probably need to be
    //       sorted by dependencies first.
    fn_body := applyReplacements(arg_map, fn_body);
    fn_body := optimizeBody(fn_body);
    ctrl := evaluateStatements(fn_body, body_context);

    if ctrl <> FlowControl.ASSERTION then
      result := createResult(arg_map, fn.outputs);
    else
      fail();
    end if;
  else
    // Make sure we always decrease the call counter even if the evaluation fails.
    Pointer.update(call_counter, call_count - 1);
    fail();
  end try;

  if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
    print(AbsynUtil.pathString(Function.name(fn)) + " => ");
    print(Expression.toString(result));
    print("\nArguments:\n");
    print(UnorderedMap.toString(arg_map, InstNode.name, Expression.toString));
    print("\n");
  end if;

  Pointer.update(call_counter, call_count - 1);
end evaluateNormal;

function evaluateExternal
  input Function fn;
  input list<Expression> args;
  input EvalTarget target;
  output Expression result;
protected
  String name, lang;
  ComponentRef output_ref;
  Option<SCode.Annotation> ann;
  list<Expression> ext_args;
algorithm
  Sections.EXTERNAL(name = name, args = ext_args, outputRef = output_ref, language = lang, ann = ann) :=
    Class.getSections(InstNode.getClass(InstNode.fromHandle(fn.node)));

  try
    result := match lang
      case "builtin"
        // Functions defined as 'external "builtin"', delegate to Ceval.
        then Ceval.evalBuiltinCall(fn, args, NFCeval.noTarget);

      case "FORTRAN 77"
        // This had better be a Lapack function.
        then evaluateExternal2(name, fn, args, ext_args);

      case _
        guard Autoconf.isWasm and name == "OpenModelica_regex"
        // The wasm build has no library with this function.
        then evaluateOpenModelicaRegex(args);

      case _
        guard not InstContext.inInstanceAPI(target.context)
        // For anything else, try to call the function via FFI.
        then callExternalFunction(name, fn, args, ext_args, output_ref, ann, InstContext.inScripting(target.context));
    end match;
  else
    if EvalTarget.hasInfo(target) then
      Error.addSourceMessage(Error.FAILED_TO_EVALUATE_FUNCTION,
        {AbsynUtil.pathString(fn.path)}, EvalTarget.getInfo(target));
    end if;
    fail();
  end try;
end evaluateExternal;

function evaluateOpenModelicaRegex
  input list<Expression> args;
  output Expression result;
protected
  Integer n, max_matches;
  String str, re;
  Boolean extended, insensitive;
  list<String> strs;
  Type strs_ty;
algorithm
  {Expression.STRING(str), Expression.STRING(re), Expression.INTEGER(max_matches),
   Expression.BOOLEAN(extended), Expression.BOOLEAN(insensitive)} := args;
  (n, strs) := System.regex(str, re, max_matches, extended, insensitive);
  strs_ty := Type.ARRAY(Type.STRING(), {Dimension.fromInteger(max_matches)});
  result := Expression.TUPLE(Type.TUPLE({Type.INTEGER(), strs_ty}, NONE()),
    {Expression.INTEGER(n),
     Expression.makeArray(strs_ty, listArray(list(Expression.STRING(s) for s in strs)), true)});
end evaluateOpenModelicaRegex;

function evaluateRecordConstructor
  "Evaluates a default record constructor call by replacing any field references
   with the given arguments, optionally constant evaluating the resulting expression.

   Example:
     record R
       Real x;
       constant Real y = x / 2.0;
       Real z;
     end R;

     CALL(R, {1.0, 2.0}) => RECORD(R, {1.0, 0.5, 2.0});
   "
  input Function fn;
  input Type ty;
  input list<Expression> args;
  input Boolean evaluate = true;
  output Expression result;
protected
  ArgumentMap arg_map;
  list<Expression> expl = {};
  InstNode out_ty;
algorithm
  // Map the record fields to the arguments of the constructor.
  arg_map := createArgumentMap(fn.inputs, {}, fn.locals, args, mutableParams = false);

  // Use the node of the return type to determine the order of the variables,
  // since they might be reordered in the record constructor.
  out_ty := Type.complexNode(fn.returnType);

  // Fetch the new binding expressions for all the variables, both inputs and locals.
  for c in ClassTree.getComponents(Class.classTree(InstNode.getClass(out_ty))) loop
    expl := UnorderedMap.getOrFail(c, arg_map) :: expl;
  end for;

  // Create a new record expression from the mapped arguments.
  result := Expression.makeRecord(Function.name(fn), ty, listReverseInPlace(expl));

  // Constant evaluate the expression if requested.
  if evaluate then
    result := Ceval.evalExp(result);
  end if;
end evaluateRecordConstructor;

protected

function createArgumentMap
  input list<InstNode> inputs;
  input list<NodeHandle> outputs;
  input list<InstNode> locals;
  input list<Expression> args;
  input Boolean mutableParams;
  input Boolean buildArrayBinding = true;
  output ArgumentMap map;
protected
  Expression arg;
  list<Expression> rest_args = args;
  Function fn;
algorithm
  map := UnorderedMap.new<Expression>(InstNode.hash, InstNode.refEqual);

  // Add inputs to the argument map. Inputs are never mutable.
  for i in inputs loop
    arg :: rest_args := rest_args;

    // Clone inputs if using mutable parameters, since they might otherwise be
    // mutated if they're used in mutable outputs/locals.
    if mutableParams then
      arg := Expression.clone(arg);
    end if;

    UnorderedMap.add(i, arg, map);

    // If the argument is a function partial application, also add the function
    // node to the map so we can replace calls to it with the correct function.
    if Expression.isFunctionPointer(arg) then
      for fn in Function.getCachedFuncs(i) loop
        UnorderedMap.add(InstNode.fromHandle(fn.node), arg, map);
      end for;
    end if;
  end for;

  // Add outputs and local variables to the argument map.
  // They sometimes need to be mutable and sometimes not.
  if mutableParams then
    for o in outputs loop
      map := addMutableArgument(InstNode.fromHandle(o), map, buildArrayBinding);
    end for;
    List.fold(locals, function addMutableArgument(buildArrayBinding = buildArrayBinding), map);
  else
    for o in outputs loop
      map := addImmutableArgument(InstNode.fromHandle(o), map, buildArrayBinding);
    end for;
    List.fold(locals, function addImmutableArgument(buildArrayBinding = buildArrayBinding), map);
  end if;

  // Apply the arguments to the arguments themselves. This is done after
  // building the map to make sure all the arguments are available.
  UnorderedMap.apply(map, function applyBindingReplacement(map = map));
  // Evaluate the values of outputs and local variables.
  UnorderedMap.apply(map, evaluateReplacement);
end createArgumentMap;

function addMutableArgument
  input InstNode node;
  input output ArgumentMap map;
  input Boolean buildArrayBinding;
protected
  Expression exp;
algorithm
  exp := getBindingExp(node, map, mutableParams = true, buildArrayBinding = buildArrayBinding);
  exp := Expression.makeMutable(exp);
  UnorderedMap.add(node, exp, map);
end addMutableArgument;

function addImmutableArgument
  input InstNode node;
  input output ArgumentMap map;
  input Boolean buildArrayBinding;
protected
  Expression exp;
algorithm
  exp := getBindingExp(node, map, mutableParams = false, buildArrayBinding = buildArrayBinding);
  UnorderedMap.add(node, exp, map);
end addImmutableArgument;

function getBindingExp
  input InstNode node;
  input ArgumentMap map;
  input Boolean mutableParams;
  input Boolean buildArrayBinding;
  output Expression bindingExp;
protected
  Component comp;
  Binding binding;
algorithm
  comp := InstNode.component(node);
  binding := Component.getBinding(comp);

  if Binding.isBound(binding) then
    bindingExp := Expression.clone(Binding.getExp(binding));
  else
    bindingExp := buildBinding(node, map, mutableParams, buildArrayBinding);
  end if;
end getBindingExp;

function buildBinding
  input InstNode node;
  input ArgumentMap map;
  input Boolean mutableParams;
  input Boolean buildArrayBinding;
  output Expression result;
protected
  Type ty;
algorithm
  ty := InstNode.getType(node);
  ty := Type.mapDims(ty, function applyReplacementsDim(map = map));

  result := match ty
    // The fields of a record array can be assigned one by one.
    case Type.ARRAY(elementType = Type.COMPLEX(complexTy = ComplexType.RECORD()))
        guard buildArrayBinding and Type.hasKnownSize(ty)
      then Expression.clone(Expression.fillType(ty, buildRecordBinding(node, map, mutableParams = false)));

    case Type.ARRAY() guard buildArrayBinding
      then
        if Type.hasKnownSize(ty) then
          Expression.fillType(ty, Expression.EMPTY(Type.arrayElementType(ty)))
        else
          Expression.ARRAY(ty, listArray({}), true);

    case Type.COMPLEX() then buildRecordBinding(node, map, mutableParams);
    else Expression.EMPTY(ty);
  end match;
end buildBinding;

function applyReplacementsDim
  input ArgumentMap map;
  input output Dimension dim;
algorithm
  dim := match dim
    local
      Expression exp;

    case Dimension.EXP()
      algorithm
        exp := Expression.map(dim.exp, function applyReplacements2(map = map));
        exp := Expression.map(exp, function applyLocalReplacement(map = map));
        exp := Ceval.evalExp(exp);
      then
        Dimension.fromExp(exp, Variability.CONSTANT);

    else dim;
  end match;
end applyReplacementsDim;

function applyLocalReplacement
  "Replaces a local variable that isn't in the map yet with its binding. The
   size of an output can depend on it, and the outputs are added first."
  input ArgumentMap map;
  input output Expression exp;
protected
  InstNode node;
  Binding binding;
algorithm
  () := match exp
    case Expression.CREF(cref = ComponentRef.CREF(restCref = ComponentRef.EMPTY()))
      algorithm
        node := ComponentRef.node(exp.cref);

        if InstNode.isComponent(node) and not UnorderedMap.contains(node, map) then
          binding := Component.getBinding(InstNode.component(node));

          if Binding.isBound(binding) and Restriction.isFunction(InstNode.restriction(InstNode.explicitParent(node))) then
            exp := Expression.applySubscripts(ComponentRef.getSubscripts(exp.cref),
              Expression.map(applyBindingReplacement(Binding.getExp(binding), map),
                             function applyLocalReplacement(map = map)));
          end if;
        end if;
      then
        ();

    else ();
  end match;
end applyLocalReplacement;

function buildRecordBinding
  "Builds a binding for a record instance that doesn't have an explicit binding.
   Binding expressions will be taken from the record fields when available, and
   filled with empty expressions when not."
  input InstNode recordNode;
  input ArgumentMap map;
  input Boolean mutableParams;
  input InstNode component = recordNode "The component, if recordNode is the base class of its type.";
  output Expression result;
protected
  InstNode cls_node = InstNode.classScope(recordNode);
  Class cls = InstNode.getClass(cls_node);
  array<InstNode> comps;
  list<Expression> bindings;
  Expression exp;
  ArgumentMap local_map;
algorithm
  result := match cls
    case Class.INSTANCED_CLASS(elements = ClassTree.FLAT_TREE(components = comps))
      algorithm
        bindings := {};
        // Create a replacement tree for just the record instance. This is
        // needed for records that contain local references such as:
        //   record R
        //     Real x;
        //     Real y = x;
        //   end R;
        // In that case we need to replace the 'x' in the binding of 'y' with
        // the binding expression of 'x'.
        local_map := UnorderedMap.new<Expression>(InstNode.hash, InstNode.refEqual);

        for comp in comps loop
          exp := getBindingExp(comp, map, mutableParams, buildArrayBinding = true);

          if mutableParams then
            exp := Expression.makeMutable(exp);
          end if;

          UnorderedMap.add(comp, exp, local_map);
        end for;

        // Replace references to record fields with those fields' bindings in the tree.
        if mutableParams then
          UnorderedMap.apply(local_map, function applyBindingReplacement(map = local_map));
        else
          UnorderedMap.apply(local_map, function Expression.map(
            func = function applyFieldReplacement(recordNode = component, map = local_map)));
          UnorderedMap.apply(local_map, removeValueOfUnset);
        end if;

        bindings := UnorderedMap.valueList(local_map);
      then
        Expression.makeRecord(InstNode.fullPath(cls_node), cls.ty, bindings);

    case Class.TYPED_DERIVED() then buildRecordBinding(cls.baseClass, map, mutableParams, component);
  end match;
end buildRecordBinding;

function applyBindingReplacement
  input Expression exp;
  input ArgumentMap map;
  output Expression outExp;
algorithm
  outExp := Expression.map(exp, function applyReplacements2(map = map));
end applyBindingReplacement;

function removeValueOfUnset
  "Returns an expression without a value if it uses something without a value."
  input Expression exp;
  output Expression outExp;
protected
  Type ty;
algorithm
  outExp := match exp
    case Expression.EMPTY() then exp;
    case Expression.ARRAY() then Expression.mapArrayElements(exp, removeValueOfUnset);
    case Expression.RECORD()
      then Expression.makeRecord(exp.path, exp.ty, list(removeValueOfUnset(e) for e in exp.elements));

    else
      algorithm
        if Expression.contains(exp, Expression.isEmpty) then
          ty := Expression.typeOf(exp);
          outExp := Expression.EMPTY(Type.arrayElementType(ty));

          if Type.isArray(ty) then
            outExp := Expression.fillType(ty, outExp);
          end if;
        else
          outExp := exp;
        end if;
      then
        outExp;
  end match;
end removeValueOfUnset;

function applyFieldReplacement
  "Replaces a reference to a field of the given record. A reference from the
   scope of the record refers to the same element in an array of records."
  input InstNode recordNode;
  input ArgumentMap map;
  input output Expression exp;
protected
  list<ComponentRef> cref_parts;
  Expression repl_exp;
algorithm
  () := match exp
    case Expression.CREF()
      algorithm
        cref_parts := ComponentRef.toListReverse(exp.cref, includeScope = true);

        while not listEmpty(cref_parts) and not InstNode.refEqual(ComponentRef.node(listHead(cref_parts)), recordNode) loop
          cref_parts := listRest(cref_parts);
        end while;

        if not listEmpty(cref_parts) and ComponentRef.isFromCref(listHead(cref_parts)) then
          Error.addMessage(Error.UNSUPPORTED_LANGUAGE_FEATURE,
            {"\"evaluation of a modifier that refers to " + ComponentRef.toString(exp.cref) + "\"",
             "Assign the value in the algorithm section"});
          fail();
        elseif not listEmpty(cref_parts) and not listEmpty(listRest(cref_parts)) then
          repl_exp := applyReplacementCrefParts(map, listRest(cref_parts), exp);

          if not referenceEq(exp, repl_exp) then
            exp := Expression.map(repl_exp, function applyFieldReplacement(recordNode = recordNode, map = map));
          end if;
        end if;
      then
        ();

    else ();
  end match;
end applyFieldReplacement;

function applyReplacements
  input ArgumentMap map;
  input output list<Statement> fnBody;
algorithm
  fnBody := Statement.mapExpList(fnBody,
    function Expression.map(func = function applyReplacements2(map = map)));
end applyReplacements;

function applyReplacements2
  input ArgumentMap map;
  input output Expression exp;
algorithm
  exp := match exp
    case Expression.CREF() then applyReplacementCref(map, exp.cref, exp);
    case Expression.CALL() then applyReplacementCall(map, exp.call, exp);
    case Expression.PARTIAL_FUNCTION_APPLICATION()
      guard UnorderedMap.contains(ComponentRef.node(exp.fn), map)
      then Function.replaceAppliedFunction(exp, UnorderedMap.getOrFail(ComponentRef.node(exp.fn), map));
    case Expression.UNBOX() then exp.exp;
    else exp;
  end match;
end applyReplacements2;

function applyReplacementCref
  input ArgumentMap map;
  input ComponentRef cref;
  input Expression exp;
  output Expression outExp;
algorithm
  // Explode the cref into a list of parts in reverse order.
  outExp := applyReplacementCrefParts(map, ComponentRef.toListReverse(cref, includeScope = true), exp);

  if not referenceEq(outExp, exp) then
    outExp := Expression.map(outExp, function applyReplacements2(map = map));
  end if;
end applyReplacementCref;

function applyReplacementCrefParts
  input ArgumentMap map;
  input list<ComponentRef> crefParts;
  input Expression exp;
  output Expression outExp;
protected
  list<ComponentRef> cref_parts = crefParts;
  Option<Expression> repl_exp;
  InstNode parent, node;
algorithm
  // If the list is empty it's probably an iterator or _, which shouldn't be replaced.
  if listEmpty(cref_parts) then
    outExp := exp;
  else
    // Look up the replacement for the first part in the replacement tree.
    parent := ComponentRef.node(listHead(cref_parts));
    repl_exp := UnorderedMap.get(parent, map);

    if isSome(repl_exp) then
      SOME(outExp) := repl_exp;
    else
      outExp := exp;
      return;
    end if;

    outExp := Expression.applySubscripts(ComponentRef.getSubscripts(listHead(cref_parts)), outExp);
    cref_parts := listRest(cref_parts);

    if not listEmpty(cref_parts) then
      try
        // If the cref consists of more than one identifier we need to look up
        // the corresponding record field in the expression.
        for cr in cref_parts loop
          node := ComponentRef.node(cr);
          if isRecordArrayReference(outExp) then
            outExp := makeFieldReference(InstNode.name(node), outExp);
          else
            outExp := Expression.makeImmutable(outExp);
            outExp := Expression.recordElement(InstNode.name(node), outExp);
          end if;
          outExp := Expression.applySubscripts(ComponentRef.getSubscripts(cr), outExp);
        end for;
      else
        Error.terminate(getInstanceName() + " could not find replacement for " +
          Expression.toString(exp), sourceInfo());
      end try;
    end if;
  end if;
end applyReplacementCrefParts;

function isRecordArrayReference
  "True for a mutable array of records and for parts of it, for example x[i].y."
  input Expression exp;
  output Boolean res;
algorithm
  res := match exp
    case Expression.MUTABLE()         then Type.isArray(Expression.typeOf(exp));
    case Expression.SUBSCRIPTED_EXP() then isRecordArrayReference(exp.exp);
    case Expression.RECORD_ELEMENT()  then isRecordArrayReference(exp.recordExp);
    else false;
  end match;
end isRecordArrayReference;

function makeFieldReference
  input String fieldName;
  input Expression recordExp;
  output Expression outExp;
protected
  Type ty = Expression.typeOf(recordExp);
  Class cls = InstNode.getClass(Type.complexNode(Type.arrayElementType(ty)));
  Integer index = Class.lookupComponentIndex(fieldName, cls);
algorithm
  ty := Type.liftArrayLeftList(InstNode.getType(Class.nthComponent(index, cls)), Type.arrayDims(ty));
  outExp := Expression.RECORD_ELEMENT(recordExp, index, fieldName, ty);
end makeFieldReference;

function applyReplacementCall
  "Checks if a function call refers to a function pointer given as a function
   partial application expression, and if so replaces the call."
  input ArgumentMap map;
  input Call call;
  input Expression exp;
  output Expression outExp;
protected
  Option<Expression> repl_oexp;
  Expression repl_exp;
algorithm
  outExp := match call
    case Call.TYPED_CALL()
      algorithm
        repl_oexp := UnorderedMap.get(InstNode.fromHandle(call.fn.node), map);

        if isSome(repl_oexp) then
          SOME(repl_exp) := repl_oexp;
          outExp := if Expression.isFunctionPointer(repl_exp) then
            Function.replaceCalledFunction(call, repl_exp) else exp;
        else
          outExp := exp;
        end if;
      then
        outExp;

    else exp;
  end match;
end applyReplacementCall;

function evaluateReplacement
  "Evaluates the values of mutable variables."
  input output Expression exp;
algorithm
  () := match exp
    case Expression.MUTABLE()
      algorithm
        Expression.applyMutable(exp, evaluateReplacement2);
      then
        ();

    else ();
  end match;
end evaluateReplacement;

function evaluateReplacement2
  input output Expression exp;
algorithm
  exp := match exp
    // A mutable expression, only evaluate the expression it contains.
    case Expression.MUTABLE()
      algorithm
        Expression.applyMutable(exp, evaluateReplacement2);
      then
        exp;

    // A record expression, evaluate the fields but keep them mutable if they are.
    case Expression.RECORD()
      algorithm
        exp.elements := list(evaluateReplacement2(e) for e in exp.elements);
      then
        makeRecordFieldsMutable(exp);

    else if Expression.contains(exp, Expression.isEmpty) then exp else makeRecordFieldsMutable(Ceval.evalExp(exp));
  end match;
end evaluateReplacement2;

function makeRecordFieldsMutable
  "Makes the fields of a record value assignable."
  input output Expression exp;
algorithm
  exp := match exp
    case Expression.RECORD()
      algorithm
        exp.elements := list(if Expression.isMutable(e) then e else
          Expression.makeMutable(makeRecordFieldsMutable(e)) for e in exp.elements);
      then
        exp;

    else exp;
  end match;
end makeRecordFieldsMutable;

function optimizeBody
  input output list<Statement> body;
algorithm
  body := list(Statement.map(s, optimizeStatement) for s in body);
end optimizeBody;

function optimizeStatement
  input output Statement stmt;
algorithm
  () := match stmt
    local
      Expression iter_exp;

    // Replace iterators in for loops with mutable expressions, so we don't need
    // to do it each time we enter a for loop during evaluation.
    case Statement.FOR()
      algorithm
        // Make a mutable expression with a placeholder value.
        iter_exp := Expression.makeMutable(Expression.EMPTY(InstNode.getType(stmt.iterator)));
        // Replace the iterator with the expression in the body of the for loop.
        stmt.body := Statement.replaceIteratorList(stmt.body, stmt.iterator, iter_exp);
        // Replace the iterator node with the mutable expression too.
        stmt.iterator := InstNode.ITERATOR_NODE(iter_exp);
      then
        ();

    else ();
  end match;
end optimizeStatement;

function createResult
  input ArgumentMap map;
  input list<NodeHandle> outputs;
  output Expression exp;
protected
  list<Expression> expl;
  list<Type> types;
  Expression e;
  InstNode node;
algorithm
  if listLength(outputs) == 1 then
    node := InstNode.fromHandle(listHead(outputs));
    exp := Ceval.evalExp(UnorderedMap.getOrFail(node, map));
    exp := assertAssignedOutput({InstNode.name(node)}, exp, InstNode.info(node));
  else
    expl := {};
    types := {};

    for h in outputs loop
      node := InstNode.fromHandle(h);
      e := Ceval.evalExp(UnorderedMap.getOrFail(node, map));
      e := assertAssignedOutput({InstNode.name(node)}, e, InstNode.info(node));
      expl := e :: expl;
    end for;

    expl := listReverseInPlace(expl);
    types := list(Expression.typeOf(e) for e in expl);
    exp := Expression.TUPLE(Type.TUPLE(types, NONE()), expl);
  end if;
end createResult;

function assertAssignedOutput
  input list<String> name;
  input output Expression value;
  input SourceInfo info;
  input Boolean error = true;
protected
  list<Record.Field> fields;
  list<Expression> expl;
  String name_str;
  Option<String> opt_indices;
algorithm
  value := match value
    case Expression.RECORD()
      algorithm
        fields := Type.recordFields(value.ty);
        expl := {};

        for e in value.elements loop
          e := assertAssignedOutput(Record.Field.name(listHead(fields)) :: name, e, info, error = false);
          expl := e :: expl;
          fields := listRest(fields);
        end for;

        value.elements := listReverseInPlace(expl);
      then
        value;

    case _
      algorithm
        // Check if the value is uninitialized or contains an uninitialized array element.
        opt_indices := findUnassignedElement(value);

        if isNone(opt_indices) then
          return;
        end if;

        name_str := stringDelimitList(listReverse(name), ".");
        name_str := name_str + Util.getOption(opt_indices);

        if error then
          Error.addSourceMessageAsError(Error.UNASSIGNED_FUNCTION_OUTPUT,
            {name_str}, info);
          fail();
        else
          Error.addSourceMessage(Error.UNASSIGNED_FUNCTION_OUTPUT,
            {name_str}, info);
        end if;
      then
        // This will fail if the type is one that makeZero doesn't handle,
        // but this should really be an error anyway so that's fine.
        Expression.makeZero(Expression.typeOf(value));

    else value;
  end match;
end assertAssignedOutput;

function findUnassignedElement
  "Checks if an expression contains uninitialized values and returns a string
   option with either the position of the uninitialized value or an empty
   string if the expression is a scalar."
  input Expression value;
  input list<Integer> indices = {};
  output Option<String> indicesStr;
protected
  list<Record.Field> fields;
  Record.Field field;
  String str;
algorithm
  indicesStr := match value
    case Expression.EMPTY()
      then SOME(List.toStringCustom(listReverse(indices), intString, "", "[", ", ", "]", inPrintEmpty = false));

    case Expression.ARRAY()
      algorithm
        indicesStr := NONE();

        for i in 1:arrayLength(value.elements) loop
          indicesStr := findUnassignedElement(arrayGetNoBoundsChecking(value.elements, i), i :: indices);

          if isSome(indicesStr) then
            break;
          end if;
        end for;
      then
        indicesStr;

    case Expression.RECORD()
      algorithm
        fields := Type.recordFields(value.ty);
        indicesStr := NONE();

        for e in value.elements loop
          field :: fields := fields;
          indicesStr := findUnassignedElement(e);

          if isSome(indicesStr) then
            SOME(str) := indicesStr;
            indicesStr := SOME(List.toStringCustom(listReverse(indices), intString, "", "[", ", ", "]", inPrintEmpty = false) +
              "." + Record.Field.name(field) + str);
            break;
          end if;
        end for;
      then
        indicesStr;

    else NONE();
  end match;
end findUnassignedElement;

function evaluateStatements
  input list<Statement> stmts;
  input InstContext.Type context;
  output FlowControl ctrl = FlowControl.NEXT;
algorithm
  for s in stmts loop
    ctrl := evaluateStatement(s, context);

    if ctrl <> FlowControl.NEXT then
      break;
    end if;
  end for;
end evaluateStatements;

function evaluateStatement
  input Statement stmt;
  input InstContext.Type context;
  output FlowControl ctrl;
algorithm
  // adrpo: we really need some error handling here to detect which statement cannot be evaluated
  // try
  ctrl := match stmt
    case Statement.ASSIGNMENT() then evaluateAssignment(stmt.lhs, stmt.rhs, stmt.source, context);
    case Statement.FOR()        then evaluateFor(stmt.iterator, stmt.range, stmt.body, stmt.source, context);
    case Statement.IF()         then evaluateIf(stmt.branches, stmt.source, context);
    case Statement.ASSERT()     then evaluateAssert(stmt.condition, stmt, stmt.source, context);
    case Statement.NORETCALL()  then evaluateNoRetCall(stmt.exp, stmt.source, context);
    case Statement.WHILE()      then evaluateWhile(stmt.condition, stmt.body, stmt.source, context);
    case Statement.RETURN()     then FlowControl.RETURN;
    case Statement.BREAK()      then FlowControl.BREAK;
    else
      algorithm
        Error.terminate(getInstanceName() + " failed on " + anyString(stmt) + "\n", sourceInfo());
      then
        fail();

  end match;
  //else
  //   Error.terminate(getInstanceName() + " failed to evaluate statement " + Statement.toString(stmt) + "\n", sourceInfo());
  //   fail();
  //end try;
end evaluateStatement;

function evaluateAssignment
  input Expression lhsExp;
  input Expression rhsExp;
  input DAE.ElementSource source;
  input InstContext.Type context;
  output FlowControl ctrl = FlowControl.NEXT;
algorithm
  // assignArrayElement changes arrays in place, so a variable gets its own copy.
  assignVariable(lhsExp, Expression.clone(
    Ceval.evalExp(rhsExp, evalTargetFromSource(source, STATEMENT_CONTEXT, context))));
end evaluateAssignment;

public
function assignVariable
  input Expression variable;
  input Expression value;
algorithm
  () := match (variable, value)
    local
      Expression var, val;
      list<Expression> vals;
      Mutable<Expression> var_ptr;

    // variable := value
    case (Expression.MUTABLE(exp = var_ptr), _)
      algorithm
        Mutable.update(var_ptr, assignExp(Mutable.access(var_ptr), value));
      then
        ();

    // (var1, var2, ...) := (value1, value2, ...)
    case (Expression.TUPLE(), Expression.TUPLE(elements = vals))
      algorithm
        for var in variable.elements loop
          val :: vals := vals;
          assignVariable(var, val);
        end for;
      then
        ();

    // variable[subscript1, subscript2, ...] := value
    case (Expression.SUBSCRIPTED_EXP(exp = Expression.MUTABLE(exp = var_ptr)), _)
      algorithm
        assignSubscriptedVariable(var_ptr, variable.subscripts, value);
      then
        ();

    // variable[subscripts].field := value
    case (Expression.RECORD_ELEMENT(), _)
      algorithm
        assignReference(variable, {}, value);
      then
        ();

    // variable[subscripts].field[subscripts] := value
    case (Expression.SUBSCRIPTED_EXP(exp = Expression.RECORD_ELEMENT()), _)
      algorithm
        assignReference(variable, {}, value);
      then
        ();

    // _ := value
    case (Expression.CREF(cref = ComponentRef.WILD()), _)
      then ();

    else
      algorithm
        Error.terminate(getInstanceName() + " failed on " +
          Expression.toString(variable) + " := " + Expression.toString(value), sourceInfo());
      then
        fail();

  end match;
end assignVariable;

protected
function assignSubscriptedVariable
  input Mutable<Expression> variable;
  input list<Subscript> subscripts;
  input Expression value;
protected
  list<Subscript> subs;
algorithm
  subs := list(Subscript.eval(s) for s in subscripts);
  Mutable.update(variable, assignArrayElement(Mutable.access(variable), subs, value));
end assignSubscriptedVariable;

function assignReference
  "Assigns to a part of a variable. The path has the subscripts and the fields
   that select the part, from the outside in."
  input Expression reference;
  input list<Expression> path;
  input Expression value;
algorithm
  () := match reference
    local
      Mutable<Expression> var;

    case Expression.SUBSCRIPTED_EXP()
      algorithm
        reference.subscripts := list(Subscript.eval(s) for s in reference.subscripts);
        assignReference(reference.exp, reference :: path, value);
      then
        ();

    case Expression.RECORD_ELEMENT()
      algorithm
        assignReference(reference.recordExp, reference :: path, value);
      then
        ();

    case Expression.MUTABLE(exp = var)
      algorithm
        Mutable.update(var, assignPart(Mutable.access(var), {}, path, value));
      then
        ();

    else
      algorithm
        Error.terminate(getInstanceName() + " failed on " + Expression.toString(reference), sourceInfo());
      then
        fail();

  end match;
end assignReference;

function assignPart
  "Returns the expression with a new value for the part that the subscripts and
   the path select."
  input Expression exp;
  input list<Subscript> subscripts;
  input list<Expression> path;
  input Expression value;
  output Expression result;
algorithm
  result := match (exp, subscripts, path)
    local
      Expression part;
      list<Expression> rest_path;
      Integer index;

    case (_, {}, {}) then value;
    case (_, _ :: _, _) then assignArrayElement(exp, subscripts, value, path);

    case (_, _, (part as Expression.SUBSCRIPTED_EXP()) :: rest_path)
      then assignPart(exp, part.subscripts, rest_path, value);

    case (Expression.RECORD(), _, Expression.RECORD_ELEMENT(index = index) :: rest_path)
      algorithm
        part := assignPart(listGet(exp.elements, index), {}, rest_path, value);
        exp.elements := List.replaceAt(part, index, exp.elements);
      then
        exp;

    // The field of all records.
    case (Expression.ARRAY(), _, _)
      then assignArrayElement(exp, {Subscript.WHOLE()}, value, path);

    else
      algorithm
        Error.terminate(getInstanceName() + " failed on " + Expression.toString(exp), sourceInfo());
      then
        fail();

  end match;
end assignPart;

public
function assignArrayElement
  "Assigns to an element or a slice of an array, in place. The subscripts are
   evaluated. The path selects a part of the elements, see assignPart."
  input Expression arrayExp;
  input list<Subscript> subscripts;
  input Expression value;
  input list<Expression> path = {};
  output Expression result;
protected
  Expression sub, val;
  list<Subscript> rest_subs;
  Integer idx;
  array<Expression> subs, vals;
algorithm
  result := match (arrayExp, subscripts)
    case (Expression.ARRAY(), Subscript.INDEX(sub) :: rest_subs) guard Expression.isScalarLiteral(sub)
      algorithm
        idx := Expression.toInteger(sub);

        arrayUpdate(arrayExp.elements, idx,
          assignPart(arrayGet(arrayExp.elements, idx), rest_subs, path, value));
      then
        arrayExp;

    case (Expression.ARRAY(), Subscript.SLICE(sub) :: rest_subs)
      algorithm
        subs := Expression.arrayElements(sub);
        vals := Expression.arrayElements(value);

        if arrayLength(subs) > arrayLength(vals) then
          fail();
        end if;

        for i in 1:arrayLength(subs) loop
          sub := arrayGetNoBoundsChecking(subs, i);
          val := arrayGetNoBoundsChecking(vals, i);
          idx := Expression.toInteger(sub);
          arrayUpdate(arrayExp.elements, idx,
            assignPart(arrayGet(arrayExp.elements, idx), rest_subs, path, val));
        end for;
      then
        arrayExp;

    case (Expression.ARRAY(), Subscript.WHOLE() :: rest_subs)
      algorithm
        if listEmpty(rest_subs) and listEmpty(path) then
          arrayExp.elements := arrayCopy(Expression.arrayElements(value));
        else
          arrayExp.elements := listArray(list(assignPart(e, rest_subs, path, v) threaded for
            e in arrayExp.elements, v in Expression.arrayElements(value)));
        end if;
      then
        arrayExp;

    else
      algorithm
        Error.terminate(getInstanceName() + ": unimplemented case for " +
          Expression.toString(arrayExp) +
          Subscript.toStringList(subscripts) + " = " +
          Expression.toString(value), sourceInfo());
      then
        fail();

  end match;
end assignArrayElement;

protected
function assignExp
  input Expression lhs;
  input Expression rhs;
  output Expression result;
algorithm
  result := match lhs
    case Expression.RECORD()
      then assignRecord(lhs, rhs);

    // TODO: Handle arrays.

    else rhs;
  end match;
end assignExp;

function assignRecord
  input Expression lhs;
  input Expression rhs;
  output Expression result;
algorithm
  result := match rhs
    local
      list<Expression> elems;
      Expression e, val;
      ClassTree cls_tree;
      array<InstNode> comps;
      Type ty;

    case Expression.RECORD()
      algorithm
        Expression.RECORD(elements = elems) := lhs;

        for v in rhs.elements loop
          e :: elems := elems;
          assignVariable(e, v);
        end for;
      then
        lhs;

    case Expression.CREF()
      algorithm
        Expression.RECORD(elements = elems) := lhs;
        cls_tree := Class.classTree(InstNode.getClass(ComponentRef.node(rhs.cref)));
        comps := ClassTree.getComponents(cls_tree);

        for c in comps loop
          e :: elems := elems;
          ty := InstNode.getType(c);
          val := Expression.CREF(Type.liftArrayLeftList(ty, Type.arrayDims(rhs.ty)),
                                 ComponentRef.prefixCref(c, ty, {}, rhs.cref));
          assignVariable(e, val);
        end for;
      then
        lhs;

    else rhs;
  end match;
end assignRecord;

function evaluateFor
  input InstNode iterator;
  input Option<Expression> range;
  input list<Statement> forBody;
  input DAE.ElementSource source;
  input InstContext.Type context;
  output FlowControl ctrl = FlowControl.NEXT;
protected
  RangeIterator range_iter;
  Mutable<Expression> iter_exp;
  Expression range_exp, value;
  list<Statement> body = forBody;
  Integer i = 0, limit = Flags.getConfigInt(Flags.EVAL_LOOP_LIMIT);
algorithm
  range_exp := Ceval.evalExp(Util.getOption(range),
    evalTargetFromSource(source, STATEMENT_CONTEXT, context));
  range_iter := RangeIterator.fromExp(range_exp);

  if RangeIterator.hasNext(range_iter) then
    InstNode.ITERATOR_NODE(exp = Expression.MUTABLE(exp = iter_exp)) := iterator;

    // Loop through each value in the iteration range.
    while RangeIterator.hasNext(range_iter) loop
      (range_iter, value) := RangeIterator.next(range_iter);
      // Update the mutable expression with the iteration value and evaluate the statement.
      Mutable.update(iter_exp, value);
      ctrl := evaluateStatements(body, context);

      if ctrl <> FlowControl.NEXT then
        if ctrl == FlowControl.BREAK then
          ctrl := FlowControl.NEXT;
        end if;

        break;
      end if;

      i := i + 1;
      if i > limit then
        Error.addSourceMessage(Error.EVAL_LOOP_LIMIT_REACHED, {String(limit)},
          ElementSource.getInfo(source));
        fail();
      end if;
    end while;
  end if;
end evaluateFor;

function evaluateIf
  input list<tuple<Expression, list<Statement>>> branches;
  input DAE.ElementSource source;
  input InstContext.Type context;
  output FlowControl ctrl;
protected
  Expression cond;
  list<Statement> body;
algorithm
  for branch in branches loop
    (cond, body) := branch;

    if Expression.isTrue(Ceval.evalExp(cond, evalTargetFromSource(source, IF_COND_CONTEXT, context))) then
      ctrl := evaluateStatements(body, context);
      return;
    end if;
  end for;

  ctrl := FlowControl.NEXT;
end evaluateIf;

function evaluateAssert
  input Expression condition;
  input Statement assertStmt;
  input DAE.ElementSource source;
  input InstContext.Type context;
  output FlowControl ctrl = FlowControl.NEXT;
protected
  Expression msg, lvl;
  EvalTarget target = evalTargetFromSource(source, STATEMENT_CONTEXT, context);
algorithm
  if Expression.isFalse(Ceval.evalExp(condition, target)) then
    Statement.ASSERT(message = msg, level = lvl) := assertStmt;
    msg := Ceval.evalExp(msg, target);
    lvl := Ceval.evalExp(lvl, target);

    () := match (msg, lvl)
      case (Expression.STRING(), Expression.ENUM_LITERAL(name = "warning"))
        algorithm
          Error.addSourceMessage(Error.ASSERT_TRIGGERED_WARNING, {msg.value}, EvalTarget.getInfo(target));
        then
          ();

      case (Expression.STRING(), Expression.ENUM_LITERAL(name = "error"))
        algorithm
          Error.addSourceMessage(Error.ASSERT_TRIGGERED_ERROR, {msg.value}, EvalTarget.getInfo(target));
          ctrl := FlowControl.ASSERTION;
        then
          ();

      else
        algorithm
          Error.terminate(getInstanceName() + " failed to evaluate assert(false, " +
            Expression.toString(msg) + ", " + Expression.toString(lvl) + ")", sourceInfo());
        then
          fail();
    end match;
  end if;
end evaluateAssert;

function evaluateNoRetCall
  input Expression callExp;
  input DAE.ElementSource source;
  input InstContext.Type context;
  output FlowControl ctrl = FlowControl.NEXT;
algorithm
  Ceval.evalExp(callExp, evalTargetFromSource(source, STATEMENT_CONTEXT, context));
end evaluateNoRetCall;

function evaluateWhile
  input Expression condition;
  input list<Statement> body;
  input DAE.ElementSource source;
  input InstContext.Type context;
  output FlowControl ctrl = FlowControl.NEXT;
protected
  Integer i = 0, limit = Flags.getConfigInt(Flags.EVAL_LOOP_LIMIT);
  EvalTarget target = evalTargetFromSource(source, STATEMENT_CONTEXT, context);
algorithm
  while Expression.isTrue(Ceval.evalExp(condition, target)) loop
    ctrl := evaluateStatements(body, context);

    if ctrl <> FlowControl.NEXT then
      if ctrl == FlowControl.BREAK then
        ctrl := FlowControl.NEXT;
      end if;

      break;
    end if;

    i := i + 1;
    if i > limit then
      Error.addSourceMessage(Error.EVAL_LOOP_LIMIT_REACHED, {String(limit)},
        ElementSource.getInfo(source));
      fail();
    end if;
  end while;
end evaluateWhile;

function evalTargetFromSource
  input DAE.ElementSource source;
  input InstContext.Type context;
  input InstContext.Type currentContext;
  output EvalTarget target = EvalTarget.new(ElementSource.getInfo(source), InstContext.set(context, currentContext));
end evalTargetFromSource;

function evaluateExternal2
  input String name;
  input Function fn;
  input list<Expression> args;
  input list<Expression> extArgs;
  output Expression result;
protected
  ArgumentMap map;
  list<Expression> ext_args;
algorithm
  map := createArgumentMap(fn.inputs, fn.outputs, fn.locals, args, mutableParams = true);
  ext_args := list(Expression.map(e, function applyReplacements2(map = map)) for e in extArgs);
  evaluateExternal3(name, ext_args);
  result := createResult(map, fn.outputs);
end evaluateExternal2;

function evaluateExternal3
  input String name;
  input list<Expression> args;
algorithm
  () := match name
    case "dgeev"  algorithm EvalFunctionExt.Lapack_dgeev(args);  then ();
    case "dgegv"  algorithm EvalFunctionExt.Lapack_dgegv(args);  then ();
    case "dgels"  algorithm EvalFunctionExt.Lapack_dgels(args);  then ();
    case "dgelsx" algorithm EvalFunctionExt.Lapack_dgelsx(args); then ();
    case "dgelsy" algorithm EvalFunctionExt.Lapack_dgelsy(args); then ();
    case "dgesv"  algorithm EvalFunctionExt.Lapack_dgesv(args);  then ();
    case "dgglse" algorithm EvalFunctionExt.Lapack_dgglse(args); then ();
    case "dgtsv"  algorithm EvalFunctionExt.Lapack_dgtsv(args);  then ();
    case "dgbsv"  algorithm EvalFunctionExt.Lapack_dgtsv(args);  then ();
    case "dgesvd" algorithm EvalFunctionExt.Lapack_dgesvd(args); then ();
    case "dgetrf" algorithm EvalFunctionExt.Lapack_dgetrf(args); then ();
    case "dgetrs" algorithm EvalFunctionExt.Lapack_dgetrs(args); then ();
    case "dgetri" algorithm EvalFunctionExt.Lapack_dgetri(args); then ();
    case "dgeqpf" algorithm EvalFunctionExt.Lapack_dgeqpf(args); then ();
    case "dorgqr" algorithm EvalFunctionExt.Lapack_dorgqr(args); then ();
    case "dhseqr" algorithm EvalFunctionExt.Lapack_dhseqr(args); then ();
    else fail();
  end match;
end evaluateExternal3;

function callExternalFunction
  "Calls an external function using the FFI interface."
  input String extName;
  input Function fn;
  input list<Expression> args;
  input list<Expression> extArgs;
  input ComponentRef outputRef;
  input Option<SCode.Annotation> extAnnotation;
  input Boolean inScript;
  input Boolean debug = false;
  output Expression result;
protected
  SourceInfo info;
  String pkg_name;
  array<Expression> mapped_args;
  array<FFI.ArgSpec> specs;
  Type ret_ty;
  Expression res;
  list<Expression> output_vals;
  Integer fn_handle;
algorithm
  info := InstNode.info(InstNode.fromHandle(fn.node));
  checkExtReturnValue(outputRef, info);

  pkg_name := InstNode.name(InstNode.libraryScope(InstNode.fromHandle(fn.node)));
  fn_handle := loadLibraryFunction(pkg_name, extName, extAnnotation, inScript, debug, info);

  try
    (mapped_args, specs) := mapExternalArgs(fn, args, extArgs);
    ret_ty := if ComponentRef.isCref(outputRef) then ComponentRef.nodeType(outputRef) else Type.NORETCALL();
    (res, output_vals) := FFI.callFunction(fn_handle, mapped_args, specs, ret_ty);
    freeLibraryFunction(fn_handle, debug);
  else
    freeLibraryFunction(fn_handle, debug);
    fail();
  end try;

  if listEmpty(output_vals) then
    // No output parameters, just return the return value.
    result := res;
  else
    // Some output parameters, might require constructing a tuple.
    result := makeExternalResult(res :: output_vals, outputRef, extArgs, fn.outputs);
  end if;
end callExternalFunction;

function lookupLibraryInCache
  input String libName;
  output Integer libHandle;
protected
  list<tuple<String, Integer>> cache;
  String name;
algorithm
  cache := getGlobalRoot(Global.sharedLibraryCacheIndex);

  for l in cache loop
    (name, libHandle) := l;

    if name == libName then
      return;
    end if;
  end for;

  libHandle := -1;
end lookupLibraryInCache;

function cacheLibrary
  input String libName;
  input Integer libHandle;
protected
  list<tuple<String, Integer>> cache;
algorithm
  cache := getGlobalRoot(Global.sharedLibraryCacheIndex);
  cache := (libName, libHandle) :: cache;
  setGlobalRoot(Global.sharedLibraryCacheIndex, cache);
end cacheLibrary;

public
function clearLibraryCache
protected
  list<tuple<String, Integer>> cache;
  Integer lib_handle;
algorithm
  cache := getGlobalRoot(Global.sharedLibraryCacheIndex);

  for v in cache loop
    (_, lib_handle) := v;
    System.freeLibrary(lib_handle, false);
  end for;

  setGlobalRoot(Global.sharedLibraryCacheIndex, {});
end clearLibraryCache;

protected
function loadLibraryFunction
  "Tries to load the function with the given function that's either linked into
   the compiler itself or in a shared library provided by the user. Returns a
   handle to the function that should be freed with freeLibraryFunction when the
   function is no longer needed."
  input String libName;
  input String fnName;
  input Option<SCode.Annotation> extAnnotation;
  input Boolean inScript;
  input Boolean debug;
  input SourceInfo info;
  output Integer fnHandle = -1;
protected
  SCode.Annotation ann;
  list<String> libs = {}, dirs = {}, includes = {}, paths = {}, libs2 = {}, failures = {};
  Boolean found = false;
  Boolean msvc = System.stringFind(System.openModelicaPlatform(), "msvc") == 0;
  String installLibDir;
algorithm
  if Autoconf.os == "Windows_NT" then
    installLibDir := Settings.getInstallationDirectoryPath() + "/bin";
  else
    installLibDir := Settings.getInstallationDirectoryPath() + "/lib/" + Autoconf.triple + "/omc";
  end if;

  // Read libraries and library directories from the annotation if it exists.
  if isSome(extAnnotation) then
    SOME(ann) := extAnnotation;
    libs := parseExternalAnnotation("Library", ann);
    dirs := parseExternalAnnotation("LibraryDirectory", ann);
    includes := parseExternalAnnotation("Include", ann);
  end if;

  // Append the default path and remove any duplicates.
  dirs := ("modelica://" + libName + "/Resources/Library") :: dirs;
  libs := List.unique(libs);
  dirs := List.unique(dirs);

  // look for the lib names prefixed with 'lib' as well
  for lib in libs loop
    if not stringEmpty(lib) then
      libs2 := lib :: libs2;
      libs2 := "lib" + lib :: libs2;
    end if;
  end for;
  libs := libs2;

  // Add the special "ffi" directory inside the lib dir as the last search path.
  // This is where we put the ModelicaExternal libs right now. So that their shared
  // versions are not in the lib/omc dir complicating normal linking.
  // ( remembering we append to the front of the list as we process things )
  // A wasm build ships no such directory; its side modules serve that purpose.
  if not Autoconf.isWasm then
    for lib in libs loop
      paths := (installLibDir + "/ffi/" + lib + Autoconf.dllExt) :: paths;
    end for;
  end if;

  // Create paths for any combination of library and library directory.
  for lib in libs loop
    // For functions that are linked into the compiler itself we pass an empty
    // string to loadLibrary.
    if stringEmpty(lib) then
      paths := "" :: paths;
      continue;
    end if;

    lib := lib + Autoconf.dllExt;

    for dir in dirs loop
      // Search for both dir/lib and e.g. dir/linux64/lib.
      paths := (dir + "/" + lib) :: paths;
      paths := (dir + "/" + System.modelicaPlatform() + "/" + lib) :: paths;

      // A DLL built with MSVC, e.g. dir/win64/vs2022/lib, for an omc built with MSVC.
      if msvc then
        for compiler in listReverse(Util.msvcLibraryDirectories()) loop
          paths := (dir + "/" + System.modelicaPlatform() + "/" + compiler + "/" + lib) :: paths;
        end for;
      end if;

      // Windows and macOS also install under the openModelicaPlatform name; a
      // wasm build searches wasm32-wasip1 and, for a module needing nothing of
      // the system, wasm32.
      if Autoconf.os == "Windows_NT" or Autoconf.os == "darwin" or Autoconf.isWasm then
        if not stringEmpty(System.openModelicaPlatformAlternative()) then
          paths := (dir + "/" + System.openModelicaPlatformAlternative() + "/" + lib) :: paths;
        end if;
        paths := (dir + "/" + System.openModelicaPlatform() + "/" + lib) :: paths;
      end if;

    end for;

    paths := installLibDir + "/" + lib :: paths;
  end for;

  // If no Library annotation was given, search the functions linked into the
  // compiler itself, and in a script also ModelicaExternalC, which e.g.
  // ModelicaStrings_length is called from without one. A wasm build always
  // searches the compiler: the shared libraries it carries are what it has in
  // place of those.
  if inScript and listEmpty(libs) and listEmpty(includes) and not Autoconf.isWasm then
    for lib in {"ModelicaExternalC", "libModelicaExternalC"} loop
      paths := (installLibDir + "/ffi/" + lib + Autoconf.dllExt) :: paths;
    end for;
  end if;

  if listEmpty(libs) or Autoconf.isWasm then
    paths := "" :: paths;
  end if;

  // The messages the search produces are about paths the user never asked for,
  // so keep them out of the way; what went wrong is collected separately and
  // reported below if nothing worked.
  ErrorExt.setCheckpoint(getInstanceName());

  // First ask for every symbol in the library to be resolved, which is what
  // calling through it will need.
  (fnHandle, found, failures) := searchLibraryPaths(paths, fnName, lazy = false, debug = debug);

  if not found then
    // Nothing. Try again binding lazily: a library that has an unresolvable
    // symbol somewhere else in it can still provide this function.
    (fnHandle, found, failures) := searchLibraryPaths(paths, fnName, lazy = true, debug = debug);
  end if;

  ErrorExt.rollBack(getInstanceName());

  if not found then
    Error.addSourceMessage(Error.EXTERNAL_FUNCTION_NOT_FOUND,
      {fnName, stringDelimitList(failures, "\n")}, info);
    fail();
  end if;
end loadLibraryFunction;

function searchLibraryPaths
  "Tries each candidate path in turn, and says of each one why it did not
   provide the function: there is nothing there, it would not load, or it
   loaded and does not define it."
  input list<String> paths;
  input String fnName;
  input Boolean lazy;
  input Boolean debug;
  output Integer fnHandle = -1;
  output Boolean found = false;
  output list<String> failures = {};
protected
  Integer lib_handle;
  String file, reason;
  Boolean resolved;
algorithm
  for path in paths loop
    reason := "";
    resolved := true;

    try
      file := if stringEmpty(path) then "" else uriToFilename(path);
    else
      file := path;
      resolved := false;
      reason := "not a usable file name";
    end try;

    if resolved then
      lib_handle := lookupLibraryInCache(file);

      if lib_handle == -1 then
        try
          lib_handle := if lazy then
            System.loadLibraryLazy(file, relativePath = false, printDebug = debug) else
            System.loadLibrary(file, relativePath = false, printDebug = debug);
          cacheLibrary(file, lib_handle);
        else
          lib_handle := -1;
          reason := System.getLoadLibraryError();
          reason := if stringEmpty(reason) then "cannot be loaded" else
                    "cannot be loaded: " + reason;
        end try;
      end if;

      if lib_handle <> -1 then
        try
          fnHandle := System.lookupFunction(lib_handle, fnName);
          found := true;
        else
          reason := "loaded, but does not define it";
        end try;
      end if;
    end if;

    if found then
      break;
    end if;

    // The empty path means the compiler's own image, which is not a path worth
    // listing back to the user.
    if not stringEmpty(file) then
      failures := describeLibraryFailure(file, reason) :: failures;
    end if;
  end for;

  failures := listReverse(failures);
end searchLibraryPaths;

function describeLibraryFailure
  input String file;
  input String reason;
  output String str;
algorithm
  str := "  " + Testsuite.friendly(file);

  if not System.regularFileExists(file) then
    str := str + " (no such file)";
  elseif not stringEmpty(reason) then
    str := str + " (" + Testsuite.friendly(reason) + ")";
  end if;
end describeLibraryFailure;

function parseExternalAnnotation
  input String name;
  input SCode.Annotation ann;
  output list<String> strl = {};
protected
  list<SCode.Mod> mods;
  Absyn.Exp exp;
algorithm
  mods := SCodeUtil.lookupAnnotations(ann, name);

  for m in mods loop
    strl := match m
      case SCode.Mod.MOD(binding = SOME(exp))
        then parseExternalAnnotationExp(exp, strl);
      else strl;
    end match;
  end for;
end parseExternalAnnotation;

function parseExternalAnnotationExp
  input Absyn.Exp exp;
  input output list<String> strl;
algorithm
  strl := match exp
    case Absyn.Exp.STRING() then exp.value :: strl;
    case Absyn.Exp.ARRAY()
      then List.fold(exp.arrayExp, parseExternalAnnotationExp, strl);
    else strl;
  end match;
end parseExternalAnnotationExp;

function freeLibraryFunction
  "Frees the function loaded by loadLibraryFunction."
  input Integer fnHandle;
  input Boolean debug;
algorithm
  System.freeFunction(fnHandle, debug);
end freeLibraryFunction;

function mapExternalArgs
  "Maps the given input arguments to the arguments in the external function
   call specifier, returning an array of mapped arguments and a corresponding
   array of FFI.ArgSpec:s for use with the FFI interface."
  input Function fn;
  input list<Expression> inputArgs;
  input list<Expression> extArgs;
  output array<Expression> mappedArgs;
  output array<FFI.ArgSpec> argSpecs;
protected
  ArgumentMap arg_map;
  Expression marg;
  FFI.ArgSpec arg_spec;
  Integer args_len, i = 1;
  list<Expression> input_args;
algorithm
  input_args := list(makeExternalArg(arg) for arg in inputArgs);
  arg_map := createArgumentMap(fn.inputs, fn.outputs, fn.locals, input_args,
    mutableParams = false, buildArrayBinding = false);

  args_len := listLength(extArgs);
  mappedArgs := arrayCreateNoInit(args_len, Expression.INTEGER(0));
  argSpecs := arrayCreateNoInit(args_len, FFI.ArgSpec.INPUT);

  for ext_arg in extArgs loop
    (marg, arg_spec) := mapExternalArg(ext_arg, arg_map, fn);
    mappedArgs[i] := marg;
    argSpecs[i] := arg_spec;
    i := i + 1;
  end for;
end mapExternalArgs;

function makeExternalArg
  input Expression arg;
  output Expression extArg;
algorithm
  extArg := match arg
    case Expression.FILENAME() then Expression.STRING(arg.filename);
    else arg;
  end match;
end makeExternalArg;

function mapExternalArg
  input Expression extArg;
  input ArgumentMap argMap;
  input Function fn;
  output Expression arg;
  output FFI.ArgSpec spec;
protected
  InstNode cr_node;
algorithm
  arg := applyBindingReplacement(extArg, argMap);
  arg := Ceval.evalExp(arg);

  spec := match extArg
    case Expression.CREF()
      algorithm
        cr_node := ComponentRef.node(ComponentRef.last(extArg.cref));

        if InstNode.isProtected(cr_node) then
          spec := FFI.ArgSpec.LOCAL;
        elseif InstNode.isOutput(cr_node) then
          spec := FFI.ArgSpec.OUTPUT;
        else
          spec := FFI.ArgSpec.INPUT;
        end if;
      then
        spec;

    else FFI.ArgSpec.INPUT;
  end match;
end mapExternalArg;

function makeExternalResult
  "Constructs a tuple with the output values of an external function returning
   multiple values via output parameters. The first value in the list is assumed
   to be the value returned by the function, or Expression.EMPTY if the function
   doesn't return any value."
  input list<Expression> values;
  input ComponentRef outputRef;
  input list<Expression> extArgs;
  input list<NodeHandle> outputs;
  output Expression outExp;
protected
  ArgumentMap arg_map;
  Expression val;
  list<Expression> vals, ret_vals;
  ComponentRef cref;
algorithm
  arg_map := UnorderedMap.new<Expression>(InstNode.hash, InstNode.refEqual);
  val :: vals := values;

  if ComponentRef.isCref(outputRef) then
    UnorderedMap.addUnique(ComponentRef.node(outputRef), val, arg_map);
  end if;

  for ext_arg in extArgs loop
    () := match ext_arg
      case Expression.CREF()
        guard InstNode.isOutput(ComponentRef.node(ComponentRef.last(ext_arg.cref)))
        algorithm
          val :: vals := vals;
          UnorderedMap.addUnique(ComponentRef.node(ext_arg.cref), val, arg_map);
        then
          ();

      else ();
    end match;
  end for;

  ret_vals := list(getExternalOutputResult(InstNode.fromHandle(o), arg_map) for o in outputs);
  outExp := Expression.makeTuple(ret_vals);
end makeExternalResult;

function getExternalOutputResult
  input InstNode outputNode;
  input ArgumentMap map;
  output Expression exp;
protected
  Option<Expression> oexp;
  array<InstNode> comps;
  list<Expression> expl;
  InstNode cls_node;
algorithm
  oexp := UnorderedMap.get(outputNode, map);

  if isSome(oexp) then
    SOME(exp) := oexp;
  elseif InstNode.isRecord(outputNode) then
    cls_node := InstNode.classScope(outputNode);
    comps := ClassTree.getComponents(Class.classTree(InstNode.getClass(cls_node)));

    expl := {};
    for c in comps loop
      expl := getExternalOutputResult(c, map) :: expl;
    end for;

    exp := Expression.makeRecord(InstNode.fullPath(cls_node),
      InstNode.getType(cls_node), listReverseInPlace(expl));
  else
    Error.terminate(getInstanceName() +
      " failed to find return value for output " + InstNode.name(outputNode), sourceInfo());
  end if;
end getExternalOutputResult;

function checkExtReturnValue
  "Checks that an external function doesn't return something we don't yet
   support."
  input ComponentRef cref;
  input SourceInfo info;
algorithm
  if ComponentRef.isCref(cref) and Type.isRecord(ComponentRef.nodeType(cref)) then
    Error.addSourceMessage(Error.UNSUPPORTED_LANGUAGE_FEATURE,
      {"\"record return value in external function\"", "Pass the record as an output parameter"}, info);
    fail();
  end if;
end checkExtReturnValue;

annotation(__OpenModelica_Interface="nf_frontend");
end NFEvalFunction;

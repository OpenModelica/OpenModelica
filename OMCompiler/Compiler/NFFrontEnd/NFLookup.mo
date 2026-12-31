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

encapsulated package NFLookup
" file:        NFLookup.mo
  package:     NFLookup
  description: Lookup functions for NFInst
"

import Absyn;
import AbsynUtil;
import Attributes = NFAttributes;
import SCode;
import Dump;
import ErrorTypes;
import Global;
import NFBuiltin;
import Inst = NFInst;
import Class = NFClass;
import NFInstNode.InstNode;
  import NFInstNode;
import NFLookupState.LookupState;
import Type = NFType;
import ComponentRef = NFComponentRef;
import InstContext = NFInstContext;
import InstNodeType = NFInstNode.InstNodeType;

protected
import NFInstNode.NodeTree;
import NFInstNode.CachedData;
import Component = NFComponent;
import Subscript = NFSubscript;
import ComplexType = NFComplexType;
import Error;
import ErrorExt;
import List;
import UnorderedMap;
import Modifier = NFModifier;
import BackendInterface;
import Settings;
import Testsuite;
import AbsynToSCode;
import NFClassTree.ClassTree;
import SCodeUtil;
import System;

public
type MatchType = enumeration(FOUND, NOT_FOUND, PARTIAL);

function lookupClassName
  input Absyn.Path name;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  input Boolean checkAccessViolations = true;
  output InstNode node;
  output list<InstNode> prefixes "The classes the name was looked up through, see lookupName.";
protected
  LookupState state;
algorithm
  (node, state, prefixes) := lookupNameWithError(name, scope, context, info, Error.LOOKUP_ERROR, checkAccessViolations);
  LookupState.assertClass(state, node, name, context, info);
end lookupClassName;

function lookupBaseClassName
  input Absyn.Path name;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output list<InstNode> nodes;
protected
  LookupState state;
algorithm
  try
    (nodes, state) := lookupNames(name, scope, context);
  else
    Error.addSourceMessage(Error.LOOKUP_BASECLASS_ERROR,
      {AbsynUtil.pathString(name), InstNode.scopeName(scope)}, info);
    fail();
  end try;

  LookupState.assertClass(state, listHead(nodes), name, context, info);
end lookupBaseClassName;

function lookupComponent
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  input SourceInfo info;
  output ComponentRef foundCref;
  output InstNode foundScope "The scope the cref was found in.";
protected
  LookupState state;
  InstNode node;
algorithm
  try
    (foundCref, foundScope, state) := lookupComponentCref(cref, scope, context);
    node := ComponentRef.node(foundCref);
    // Don't allow the node to be a name node, except in annotations where it's
    // needed to handle undeclared expandable connector variables.
    false := InstNode.isName(node) and not InstContext.inAnnotation(context);
  else
    Error.addSourceMessageAndFail(Error.LOOKUP_VARIABLE_ERROR,
      {Dump.printComponentRefStr(cref), InstNode.scopeName(scope)}, info);
  end try;

  state := fixTypenameState(node, state, context);
  LookupState.assertComponent(state, node, cref, context, info);
end lookupComponent;

function lookupConnector
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  input SourceInfo info;
  output ComponentRef foundCref;
  output InstNode foundScope "The scope the cref was found in.";
protected
  LookupState state;
  InstNode node;
algorithm
  try
    (foundCref, foundScope, state) := lookupCref(cref, scope, context);
  else
    Error.addSourceMessageAndFail(Error.LOOKUP_VARIABLE_ERROR,
      {Dump.printComponentRefStr(cref), InstNode.scopeName(scope)}, info);
  end try;

  node := ComponentRef.node(foundCref);
  state := fixTypenameState(node, state, context);
  LookupState.assertComponent(state, node, cref, context, info);
end lookupConnector;

function fixTypenameState
  input InstNode component;
  input output LookupState state;
  input InstContext.Type context;
protected
  Type ty;
algorithm
  if InstNode.isClass(component) then
    ty := InstNode.getType(Inst.expand(component, context));

    state := match ty
      case Type.ENUMERATION() then LookupState.COMP();
      case Type.BOOLEAN() then LookupState.COMP();
      else state;
    end match;
  end if;
end fixTypenameState;

function lookupLocalComponent
  "Looks up a component in the local scope, without searching in any enclosing
   scopes. The found scope is returned since it can be different from the given
   scope in the case where the cref refers to an outer component."
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  input SourceInfo info;
  output ComponentRef foundCref;
  output InstNode foundScope "The scope the cref was found in.";
protected
  LookupState state;
  InstNode node;
algorithm
  (foundCref, foundScope, state) := lookupLocalCref(cref, scope, context, info);
  LookupState.assertComponent(state, ComponentRef.node(foundCref), cref, context, info);
end lookupLocalComponent;

function lookupFunctionName
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  input SourceInfo info;
  output ComponentRef foundCref;
  output InstNode foundScope;
protected
  LookupState state;
  InstNode node;
algorithm
  try
    (foundCref, foundScope, state) := lookupFunctionCref(cref, scope, context);
    node := ComponentRef.node(foundCref);
    false := InstNode.isName(node);
  else
    Error.addSourceMessageAndFail(Error.LOOKUP_FUNCTION_ERROR,
      {Dump.printComponentRefStr(cref), InstNode.scopeName(scope)}, info);
  end try;

  (foundCref, state) := fixExternalObjectCall(node, foundCref, state);
  LookupState.assertFunction(state, node, cref, context, info);
end lookupFunctionName;

function lookupFunctionNameSilent
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  output ComponentRef foundCref;
  output InstNode foundScope;
protected
  LookupState state;
  InstNode node;
algorithm
  (foundCref, foundScope, state) := lookupFunctionCref(cref, scope, context);
  node := ComponentRef.node(foundCref);
  (foundCref, state) := fixExternalObjectCall(node, foundCref, state);
  true := LookupState.isFunction(state, node);
end lookupFunctionNameSilent;

function lookupFunctionCref
  "In a script, a simple name that is not found, or is not a function, is
   looked up in OpenModelica.Scripting before a library with that name is
   loaded, so that e.g. simulate(M) needs no qualification and val(x, t) works
   with a model named val loaded."
  input Absyn.ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  output ComponentRef foundCref;
  output InstNode foundScope;
  output LookupState state;
algorithm
  if InstContext.inScripting(context) and AbsynUtil.crefIsIdent(cref) then
    try
      (foundCref, foundScope, state) := lookupCref(cref, scope, context, loadLibraries = false);
      true := LookupState.isFunction(state, ComponentRef.node(foundCref));
      return;
    else
    end try;

    try
      (foundCref, foundScope, state) := lookupScriptingCref(cref, scope, context);
      return;
    else
    end try;
  end if;

  (foundCref, foundScope, state) := lookupCref(cref, scope, context);
end lookupFunctionCref;

function lookupComponentCref
  "In a script, a qualified name whose first part is not found is looked up in
   OpenModelica.Scripting before a library with that name is loaded, so that
   e.g. LinePattern.Dash needs no qualification."
  input Absyn.ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  output ComponentRef foundCref;
  output InstNode foundScope;
  output LookupState state;
protected
  Boolean qualified;
algorithm
  qualified := match cref
    case Absyn.ComponentRef.CREF_QUAL() then true;
    else false;
  end match;

  if qualified and InstContext.inScripting(context) then
    try
      (foundCref, foundScope, state) := lookupCref(cref, scope, context, loadLibraries = false);
      return;
    else
    end try;

    try
      (foundCref, foundScope, state) := lookupCref(
        Absyn.CREF_QUAL("OpenModelica", {}, Absyn.CREF_QUAL("Scripting", {}, cref)), scope, context);
      return;
    else
    end try;
  end if;

  (foundCref, foundScope, state) := lookupCref(cref, scope, context);
end lookupComponentCref;

function lookupScriptingCref
  input Absyn.ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  output ComponentRef foundCref;
  output InstNode foundScope;
  output LookupState state;
algorithm
  true := InstContext.inScripting(context) and AbsynUtil.crefIsIdent(cref);
  (foundCref, foundScope, state) := lookupCref(
    Absyn.CREF_QUAL("OpenModelica", {}, Absyn.CREF_QUAL("Scripting", {}, cref)), scope, context);
end lookupScriptingCref;

function fixExternalObjectCall
  "Changes calls to external objects so that the constructor is called instead,
   i.e. a call such as
     'ExtObj eo = ExtObj(...)'
   is changed to
     'ExtObj eo = ExtObj.constructor(...)'"
  input InstNode node;
  input output ComponentRef cref;
  input output LookupState state;
protected
  Class cls;
  NFInstNode.ScopeRef constructor;
algorithm
  // If it's not a class it can't be an external object.
  if not LookupState.isClass(state) then
    return;
  end if;

  // External objects are identified by extending from ExternalObject, so the
  // node needs to be expanded before we know whether it's an external object or
  // not. Components are instantiated before their bindings, so in proper models
  // we shouldn't get any non-expanded external objects here. But to avoid
  // getting weird errors in erroneous models we make sure it's expanded anyway.
  Inst.expand(node, NFInstContext.NO_CONTEXT);
  cls := InstNode.getClass(node);

  () := match cls
    case Class.PARTIAL_BUILTIN(ty = Type.COMPLEX(complexTy =
        ComplexType.EXTERNAL_OBJECT(constructor = constructor)))
      algorithm
        cref := ComponentRef.prefixCref(InstNode.borrow(constructor), Type.UNKNOWN(), {}, cref);
        state := LookupState.FUNC();
      then
        ();

    else ();
  end match;
end fixExternalObjectCall;

function lookupImport
  input Absyn.Path name;
  input InstNode scope;
  input SourceInfo info;
  output InstNode element;
protected
  LookupState state;
algorithm
  (element, state) := lookupNameWithError(name, InstNode.topScope(scope),
    NFInstContext.NO_CONTEXT, info, Error.LOOKUP_IMPORT_ERROR);
  LookupState.assertImport(state, element, name, info);
end lookupImport;

function lookupCrefWithError
  input Absyn.ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  input ErrorTypes.Message errMsg;
  output ComponentRef foundCref;
  output InstNode foundScope;
  output LookupState state;
algorithm
  try
    (foundCref, foundScope, state) := lookupCref(cref, scope, context);
  else
    Error.addSourceMessage(errMsg,
      {Dump.printComponentRefStr(cref), InstNode.scopeName(scope)}, info);
    fail();
  end try;
end lookupCrefWithError;

function lookupCref
  "This function will look up an Absyn.ComponentRef in the given scope, and
   construct a ComponentRef from the found nodes. The scope where the first part
   of the cref was found will also be returned."
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  input Boolean loadLibraries = true;
  output ComponentRef foundCref;
  output InstNode foundScope "The scope where the first part of the cref was found.";
  output LookupState state;
protected
  InstNode node;
  Boolean in_enclosing, is_iterator;
algorithm
  (foundCref, foundScope, state) := match cref
    case Absyn.ComponentRef.CREF_IDENT()
      algorithm
        (_, foundCref, foundScope, in_enclosing, _, state) := lookupSimpleCref(cref.name, cref.subscripts, scope, context, loadLibraries);
        state := LookupState.checkCrefVariability(foundCref, in_enclosing, context, state);
      then
        (foundCref, foundScope, state);

    case Absyn.ComponentRef.CREF_QUAL()
      algorithm
        (node, foundCref, foundScope, in_enclosing, is_iterator, state) := lookupSimpleCref(cref.name, cref.subscripts, scope, context, loadLibraries);
        (foundCref, foundScope, state) :=
          lookupCrefInNode(cref.componentRef, node, is_iterator, foundCref, foundScope, state, context);
        state := LookupState.checkCrefVariability(foundCref, in_enclosing, context, state);
      then
        (foundCref, foundScope, state);

    case Absyn.ComponentRef.CREF_FULLYQUALIFIED()
      then lookupCref(cref.componentRef, InstNode.topScope(scope), context, loadLibraries);

    case Absyn.ComponentRef.WILD()
      then (ComponentRef.WILD(), scope, LookupState.PREDEF_COMP());

    case Absyn.ComponentRef.ALLWILD()
      then (ComponentRef.WILD(), scope, LookupState.PREDEF_COMP());
  end match;
end lookupCref;

function lookupLocalCref
  "Looks up a cref in the local scope without going into any enclosing scopes."
  input Absyn.ComponentRef cref;
  input InstNode scope "The scope to look in.";
  input InstContext.Type context;
  input SourceInfo info;
  output ComponentRef foundCref;
  output InstNode foundScope "The scope where the first part of the cref was found.";
  output LookupState state;
protected
  InstNode node;
  Boolean is_iterator;
algorithm
  try
    (foundCref, foundScope, state) := match cref
      case Absyn.ComponentRef.CREF_IDENT()
        algorithm
          (node, foundScope) := lookupLocalSimpleCref(cref.name, scope);
          state := LookupState.nodeState(node);
        then
          (ComponentRef.fromAbsyn(node, cref.subscripts), foundScope, state);

      case Absyn.ComponentRef.CREF_QUAL()
        algorithm
          (node, foundScope, is_iterator) := lookupLocalSimpleCref(cref.name, scope);
          state := LookupState.nodeState(node);
          foundCref := ComponentRef.fromAbsyn(node, cref.subscripts, isIterator = is_iterator);
          (foundCref, foundScope, state) :=
            lookupCrefInNode(cref.componentRef, node, is_iterator, foundCref, foundScope, state, context);
        then
          (foundCref, foundScope, state);
    end match;
  else
    Error.addSourceMessage(Error.LOOKUP_VARIABLE_ERROR,
      {Dump.printComponentRefStr(cref), InstNode.scopeName(scope)}, info);
    fail();
  end try;
end lookupLocalCref;

function lookupInner
  "Looks up the corresponding inner node given an outer node."
  input InstNode outerNode;
  input InstNode scope;
  output InstNode innerNode;
protected
  String name = InstNode.name(outerNode);
  InstNode cur_scope = scope;
  InstNode prev_scope = scope;
  Boolean in_model = false;
algorithm
  while not InstNode.isEmpty(cur_scope) loop
    try
      // Check if we have an element with the same name as the outer node in this scope.
      innerNode := InstNode.resolveOuter(Class.lookupElement(name, InstNode.getClass(cur_scope)));
      true := InstNode.isInner(innerNode);
      return;
    else
      if InstNode.isRootClass(InstNode.getDerivedNode(cur_scope)) then
        // Stop looking if we reach the root class.
        in_model := true;
        prev_scope := InstNode.topScope(cur_scope);
        cur_scope := InstNode.EMPTY_NODE();
      else
        // Otherwise continue looking in the instance parent's scope.
        prev_scope := cur_scope;
        cur_scope := InstNode.instanceParent(cur_scope);
      end if;
    end try;
  end while;

  if in_model then
    // No inner found, try to generate one.
    innerNode := generateInner(outerNode, InstNode.topScope(prev_scope));
  else
    // The outer element belongs to a class that encloses the model.
    innerNode := InstNode.setNodeType(InstNodeType.GENERATED_INNER(), makeInnerNode(outerNode));
  end if;
end lookupInner;

function lookupLocalSimpleName
  "Looks up a name in the given scope, without continuing the search in any
   enclosing scopes if the name isn't found."
  input String name;
  input InstNode scope;
  output InstNode node;
  output Boolean isImport;
algorithm
  (node, isImport) := Class.lookupElement(name, InstNode.getClass(scope));
  node := InstNode.resolveInner(node);
end lookupLocalSimpleName;

function lookupSimpleName
  input String name;
  input InstNode scope;
  input InstContext.Type context;
  output InstNode node;
  output Boolean selfReference = false;
protected
  InstNode cur_scope = scope;
  Boolean require_builtin = false;
  Boolean loaded = false;
algorithm
  if InstContext.inAnnotation(context) then
    // If in an annotation context, check the annotation environment first.
    try
      node := lookupLocalSimpleName(name, InstNode.annotationScope(scope));
      return;
    else
    end try;
  end if;

  // Look for the name in each enclosing scope, until it's either found or we
  // run out of scopes.
  for i in 1:Global.recursionDepthLimit loop
    try
      node := lookupLocalSimpleName(name, cur_scope);

      if require_builtin then
        true := InstNode.isBuiltin(node);
      end if;

      return;
    else
      // If the scope is encapsulated, continue looking among the builtin
      // classes in the top scope.
      if InstNode.isEncapsulated(cur_scope) then
        // Do parentScope first to avoid an infinite loop if we're already in the top scope.
        cur_scope := InstNode.topScope(InstNode.parentScope(cur_scope));
        require_builtin := true;
      elseif name == InstNode.name(cur_scope) and InstNode.isClass(cur_scope) or
             name == InstNode.name(InstNode.classScope(cur_scope)) then
        // If the scope has the same name as we're looking for we can just return it.
        node := InstNode.classScope(cur_scope);
        selfReference := true;
        return;
      else
        if InstNode.isTopScope(cur_scope) and not loaded and not require_builtin then
          // If the name couldn't be found in any scope, try to load a library
          // with that name and then try to look it up in the top scope again.
          loaded := true;
          loadLibrary(name, cur_scope);
        else
          // Otherwise, continue in the enclosing scope.
          cur_scope := InstNode.parentScope(cur_scope);
        end if;
      end if;
    end try;
  end for;

  Error.addMessage(Error.RECURSION_DEPTH_REACHED,
    {String(Global.recursionDepthLimit), InstNode.name(scope)});
  fail();
end lookupSimpleName;

function lookupSimpleNameRootPath
  "Returns the qualified path needed to find the given name in the given scope
  that's either a root class or a class somewhere inside a root class. If the
  name is found outside the root class it's fully qualified, otherwise it's
  returned as it is."
  input String name;
  input InstNode scope;
  input InstContext.Type context;
  output Absyn.Path path;
protected
  InstNode node, cur_scope = scope;
  Boolean in_root_class = true;
algorithm
  if InstContext.inAnnotation(context) then
    try
      lookupLocalSimpleName(name, InstNode.annotationScope(scope));
      // Name refers to builtin annotation that shouldn't be qualified.
      path := Absyn.Path.IDENT(name);
      return;
    else
    end try;
  end if;

  for i in 1:Global.recursionDepthLimit loop
    try
      node := Class.lookupElement(name, InstNode.getClass(cur_scope));

      if in_root_class then
        // If we're still inside the root class, then the name doesn't need to be qualified.
        path := Absyn.Path.IDENT(name);
      else
        // Otherwise, fully qualify the path.
        path := AbsynUtil.makeFullyQualified(InstNode.fullPath(node));
      end if;

      return;
    else
      if InstNode.isEncapsulated(cur_scope) then
        // If the scope is encapsulated then the name can only refer to builtin
        // classes, which are already fully qualified.
        path := Absyn.Path.IDENT(name);
        return;
      elseif name == InstNode.name(cur_scope) and InstNode.isClass(cur_scope) then
        // The current scope is the class we're looking for.
        path := if in_root_class then Absyn.Path.IDENT(name) else
                                      AbsynUtil.makeFullyQualified(InstNode.fullPath(cur_scope));
        return;
      elseif InstNode.isTopScope(cur_scope) then
        // If we reach the top scope then the name is either already fully
        // qualified or couldn't be found, in either case return name as it is.
        path := Absyn.Path.IDENT(name);
        return;
      else
        if in_root_class and InstNode.isRootClass(cur_scope) then
          // The scope was the root class, now we're start to look in the
          // enclosing scopes of the root class.
          in_root_class := false;
        end if;

        // Continue in the enclosing scope.
        cur_scope := InstNode.parentScope(cur_scope);
      end if;
    end try;
  end for;

  fail();
end lookupSimpleNameRootPath;

function lookupNameWithError
  input Absyn.Path name;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  input ErrorTypes.Message errorType;
  input Boolean checkAccessViolations = true;
  output InstNode node;
  output LookupState state;
  output list<InstNode> prefixes;
algorithm
  try
    (node, state, prefixes) := lookupName(name, scope, context, checkAccessViolations);
  else
    Error.addSourceMessage(errorType, {AbsynUtil.pathString(name), InstNode.scopeName(scope)}, info);
    fail();
  end try;
end lookupNameWithError;

function lookupName
  input Absyn.Path name;
  input InstNode scope;
  input InstContext.Type context;
  input Boolean checkAccessViolations;
  output InstNode node;
  output LookupState state;
  output list<InstNode> prefixes
    "The classes the name was looked up through, outermost first and excluding
     the node itself, as found by the lookup and not as instPackage maps them.";
protected
  Boolean self_reference;
  InstNode prefix;
algorithm
  (node, state, prefixes) := match name
    // Simple name, look it up in the given scope.
    case Absyn.Path.IDENT()
      algorithm
        (node, state, _) := lookupFirstIdent(name.name, scope, context);
      then
        (node, state, {});

    // Qualified name, look up first part in the given scope and look up the
    // rest of the name in the found element.
    case Absyn.Path.QUALIFIED()
      algorithm
        (prefix, state, self_reference) := lookupFirstIdent(name.name, scope, context);
        (node, state, prefixes) :=
          lookupLocalName(name.path, prefix, state, context, checkAccessViolations, self_reference);
      then
        (node, state, prefix :: prefixes);

    // Fully qualified path, start from top scope.
    case Absyn.Path.FULLYQUALIFIED()
      then lookupName(name.path, InstNode.topScope(scope), context, checkAccessViolations);

  end match;
end lookupName;

function lookupNames
  input Absyn.Path name;
  input InstNode scope;
  input InstContext.Type context;
  output list<InstNode> nodes;
  output LookupState state;
protected
  Boolean self_reference;
algorithm
  (nodes, state) := match name
    local
       InstNode node;

    // Simple name, look it up in the given scope.
    case Absyn.Path.IDENT()
      algorithm
        (node, state) := lookupFirstIdent(name.name, scope, context);
      then
        ({node}, state);

    // Qualified name, look up first part in the given scope and look up the
    // rest of the name in the found element.
    case Absyn.Path.QUALIFIED()
      algorithm
        (node, state, self_reference) := lookupFirstIdent(name.name, scope, context);
      then
        lookupLocalNames(name.path, node, {node}, state, context, self_reference);

    // Fully qualified path, start from top scope.
    case Absyn.Path.FULLYQUALIFIED()
      then lookupNames(name.path, InstNode.topScope(scope), context);

  end match;
end lookupNames;

function lookupFirstIdent
  "Looks up the first part of a name."
  input String name;
  input InstNode scope;
  input InstContext.Type context;
  output InstNode node;
  output LookupState state;
  output Boolean selfReference;
algorithm
  try
    // Check if the name refers to a reserved builtin name.
    node := lookupSimpleBuiltinName(name);
    state := LookupState.PREDEF_CLASS();
    selfReference := false;
  else
    // Otherwise, check each scope until the name is found.
    (node, selfReference) := lookupSimpleName(name, scope, context);
    state := LookupState.nodeState(node);
  end try;
end lookupFirstIdent;

function lookupLocalName
  "Looks up a path in the given scope, without continuing the search in any
   enclosing scopes if the path isn't found."
  input Absyn.Path name;
  input output InstNode node;
  input output LookupState state;
  input InstContext.Type context;
  input Boolean checkAccessViolations = true;
  input Boolean selfReference = false;
  output list<InstNode> prefixes = {} "See lookupName.";
protected
  Boolean is_import;
  InstNode prefix;
algorithm
  // Looking something up in a component is only legal when the name begins with
  // a component reference, and for that we use lookupCref. So if the given node
  // is a component we can immediately quit and give an error.
  if not InstNode.isClass(node) then
    state := LookupState.COMP_CLASS();
    return;
  end if;

  if not selfReference then
    node := Inst.instPackage(node, context);

    // allow lookup in partial nodes in a relaxed context
    if InstNode.isPartial(node) and not (InstContext.inRelaxed(context) or InstContext.inRedeclared(context)) then
      state := LookupState.ERROR(LookupState.PARTIAL_CLASS());
      return;
    end if;
  end if;

  // Look up the path in the scope.
  () := match name
    case Absyn.Path.IDENT()
      algorithm
        (node, is_import) := lookupLocalSimpleName(name.name, node);

        if is_import then
          state := LookupState.ERROR(LookupState.IMPORT());
        else
          state := LookupState.next(node, state, context, checkAccessViolations);
        end if;
      then
        ();

    case Absyn.Path.QUALIFIED()
      algorithm
        (prefix, is_import) := lookupLocalSimpleName(name.name, node);

        if is_import then
          node := prefix;
          state := LookupState.ERROR(LookupState.IMPORT());
        else
          state := LookupState.next(prefix, state, context, checkAccessViolations);
          (node, state, prefixes) := lookupLocalName(name.path, prefix, state, context, checkAccessViolations);
          prefixes := prefix :: prefixes;
        end if;
      then
        ();

    else
      algorithm
        Error.terminate(getInstanceName() + " was called with an invalid path.", sourceInfo());
      then
        fail();
  end match;
end lookupLocalName;

function lookupLocalNames
  "Looks up a path in the given scope, without continuing the search in any
   enclosing scopes if the path isn't found."
  input Absyn.Path name;
  input InstNode scope;
  input output list<InstNode> nodes;
  input output LookupState state;
  input InstContext.Type context;
  input Boolean selfReference = false;
protected
  InstNode node = scope;
algorithm
  // Looking something up in a component is only legal when the name begins with
  // a component reference, and for that we use lookupCref. So if the given node
  // is a component we can immediately quit and give an error.
  if not InstNode.isClass(scope) then
    state := LookupState.COMP_CLASS();
    return;
  end if;

  // If the given node extends from itself, like 'extends Modelica.Icons.***' in
  // the MSL, then it's already being instantiated here.
  if not selfReference then
    node := Inst.instPackage(node, context);

    // PartialModelicaServices is mistakenly partial in MSL versions older than
    // 3.2.3. We can't just check for Modelica 3.2 since that will break e.g. 3.2.2,
    // so just disable the check specifically for PartialModelicaServices instead.
    if InstNode.isPartial(node) and not (InstContext.inRelaxed(context) or InstContext.inRedeclared(context)) and
       not InstNode.name(node) == "PartialModelicaServices" then
      state := LookupState.ERROR(LookupState.PARTIAL_CLASS());
      return;
    end if;
  end if;

  // Look up the path in the scope.
  (nodes, state) := match name
    case Absyn.Path.IDENT()
      algorithm
        node := lookupLocalSimpleName(name.name, node);
        state := LookupState.next(node, state, context);
      then
        (node :: nodes, state);

    case Absyn.Path.QUALIFIED()
      algorithm
        node := lookupLocalSimpleName(name.name, node);
        state := LookupState.next(node, state, context);
      then
        lookupLocalNames(name.path, node, node :: nodes, state, context);

    else
      algorithm
        Error.terminate(getInstanceName() + " was called with an invalid path.", sourceInfo());
      then
        fail();
  end match;
end lookupLocalNames;

function lookupSimpleBuiltinName
  input String name;
  output InstNode builtin;
algorithm
  builtin := match name
    case "Real" then NFBuiltin.REAL_NODE;
    case "Integer" then NFBuiltin.INTEGER_NODE;
    case "Boolean" then NFBuiltin.BOOLEAN_NODE;
    case "String" then NFBuiltin.STRING_NODE;
  end match;
end lookupSimpleBuiltinName;

function lookupSimpleBuiltinCref
  input String name;
  input list<Absyn.Subscript> subs;
  output InstNode node;
  output ComponentRef cref;
  output LookupState state;
algorithm
  (node, cref, state) := match name
    case "time"
      then (NFBuiltin.TIME, NFBuiltin.TIME_CREF, LookupState.PREDEF_COMP());
    case "Boolean"
      then (NFBuiltin.BOOLEAN_NODE, NFBuiltin.BOOLEAN_CREF, LookupState.PREDEF_CLASS());
    case "Integer"
      then (NFBuiltinFuncs.INTEGER_NODE, NFBuiltinFuncs.INTEGER_CREF, LookupState.FUNC());
    case "String"
      then (NFBuiltinFuncs.STRING_NODE, NFBuiltinFuncs.STRING_CREF, LookupState.FUNC());
  end match;

  if not listEmpty(subs) then
    cref := ComponentRef.setSubscripts(list(Subscript.RAW_SUBSCRIPT(s) for s in subs), cref);
  end if;
end lookupSimpleBuiltinCref;

function lookupSimpleCref
  "This function look up a simple name as a cref in a given component."
  input String name;
  input list<Absyn.Subscript> subs;
  input InstNode scope;
  input InstContext.Type context;
  input Boolean loadLibraries = true;
  output InstNode node;
  output ComponentRef cref;
  output InstNode foundScope = scope;
  output Boolean inEnclosingScope = false;
  output Boolean isIterator = false;
  output LookupState state;
protected
  Boolean require_builtin = false;
  Boolean loaded = false;
algorithm
  try
    (node, cref, state) := lookupSimpleBuiltinCref(name, subs);
    foundScope := InstNode.topScope(foundScope);
  else
    if InstContext.inAnnotation(context) then
      // If in an annotation context, check the annotation environment first.
      try
        (node, foundScope) := lookupLocalSimpleCref(name, InstNode.annotationScope(foundScope));
        state := LookupState.nodeState(node);
        cref := ComponentRef.fromAbsyn(node, subs);
        return;
      else
      end try;
    end if;

    // Look for the name in the given scope, and if not found there continue
    // through the enclosing scopes of that scope until we either run out of
    // scopes or for some reason exceed the recursion depth limit.
    for i in 1:Global.recursionDepthLimit loop
      try
        (node, foundScope, isIterator) := lookupLocalSimpleCref(name, foundScope);

        if require_builtin then
          true := InstNode.isBuiltin(node);
        end if;

        // We found a node, return it.
        state := LookupState.nodeState(node);
        cref := ComponentRef.fromAbsyn(node, subs, isIterator = isIterator);
        return;
      else
        // Stop if the current scope is encapsulated.
        if InstNode.isEncapsulated(foundScope) then
          foundScope := InstNode.topScope(InstNode.parentScope(foundScope));
          require_builtin := true;
        else
          if loadLibraries and InstNode.isTopScope(foundScope) and not loaded and not require_builtin then
            // If the name couldn't be found in any scope, try to load a library
            // with that name and then try to look it up in the top scope again.
            loaded := true;
            loadLibrary(name, foundScope);
          else
            // Look in the next enclosing scope.
            inEnclosingScope := not InstNode.isImplicit(foundScope);
            foundScope := InstNode.parentScope(foundScope);
          end if;
        end if;
      end try;
    end for;

    Error.addMessage(Error.RECURSION_DEPTH_REACHED,
      {String(Global.recursionDepthLimit), InstNode.scopeName(foundScope)});
    fail();
  end try;
end lookupSimpleCref;

function lookupLocalSimpleCref
  "This function look up a simple name as a cref in a given component, without
   searching in any enclosing scope."
  input String name;
  input InstNode scope;
  output InstNode node;
  output InstNode foundScope = scope;
  output Boolean isIterator = false;
protected
  Boolean is_import;
algorithm
  (node, is_import) := match foundScope
    case InstNode.IMPLICIT_SCOPE()
      then (lookupIterator(name, foundScope.locals), false);
    case InstNode.CLASS_NODE()
      then Class.lookupElement(name, InstNode.getClass(foundScope));
    case InstNode.COMPONENT_NODE()
      then Class.lookupElement(name, InstNode.getClass(foundScope));
    case InstNode.INNER_OUTER_NODE()
      then Class.lookupElement(name, InstNode.getClass(foundScope.innerNode));
  end match;

  if is_import then
    foundScope := InstNode.parent(node);
  elseif InstNode.isInnerOuterNode(node) then
    // If the node is an outer node, return the inner instead.
    node := InstNode.resolveInner(node);
    foundScope := InstNode.parent(node);
  else
    isIterator := InstNode.isIterator(node);
  end if;
end lookupLocalSimpleCref;

function lookupIterator
  input String name;
  input list<InstNode> iterators;
  output InstNode iterator;
algorithm
  for i in iterators loop
    if name == InstNode.name(i) then
      iterator := i;
      return;
    end if;
  end for;

  fail();
end lookupIterator;

function lookupCrefInNode
  input Absyn.ComponentRef cref;
  input InstNode node;
  input Boolean isIterator;
  input output ComponentRef foundCref;
  input output InstNode foundScope;
  input output LookupState state;
  input InstContext.Type context;
protected
  InstNode scope;
  InstNode n, cls_node;
  String name;
  Class cls;
  Boolean is_import, scope_is_class;
algorithm
  if LookupState.isError(state) or (InstContext.inConnect(context) and InstNode.isEmpty(node)) then
    return;
  end if;

  scope := node;
  scope_is_class := InstNode.isClass(scope);

  if scope_is_class then
    scope := Inst.instPackage(node, context);

    if InstNode.isPartial(scope) and not (InstContext.inRelaxed(context) or InstContext.inRedeclared(context)) then
      state := LookupState.ERROR(LookupState.PARTIAL_CLASS());
      return;
    end if;
  elseif InstNode.isGeneratedInner(scope) and Component.isDefinition(InstNode.component(scope)) then
    // The scope is a generated inner component that hasn't been instantiated,
    // it needs to be instantiated to continue lookup.
    Inst.instComponent(scope, NFAttributes.DEFAULT_ATTR, Modifier.NOMOD(), true, 0, NFInstContext.CLASS);
  elseif InstNode.isComponent(scope) then
    Inst.instDeclaredLater(InstNode.resolveOuter(scope));
  end if;

  name := AbsynUtil.crefFirstIdent(cref);
  cls_node := InstNode.classScope(scope);

  if InstNode.isEmpty(cls_node) then
    foundCref := ComponentRef.fromAbsynCref(cref, foundCref);
    return;
  end if;

  cls := InstNode.getClass(cls_node);

  try
    (n, is_import) := Class.lookupElement(name, cls);
  else
    true := InstNode.isComponent(node);
    true := Class.isExpandableConnectorClass(cls) or InstContext.inInstanceAPI(context);
    foundCref := ComponentRef.fromAbsynCref(cref, foundCref);
    return;
  end try;

  if is_import then
    state := LookupState.ERROR(LookupState.IMPORT());
    foundCref := ComponentRef.fromAbsyn(n, {}, foundCref);
    return;
  end if;

  (n, foundCref, foundScope) := resolveInnerCref(n, foundCref, foundScope);
  foundCref := ComponentRef.fromAbsyn(n, AbsynUtil.crefFirstSubs(cref), foundCref, isIterator = isIterator);

  if scope_is_class and not InstContext.inRelaxed(context) and
     LookupState.isNonConstantComponent(n) then
    // An element found in a non-package must be encapsulated. So if we find a
    // non-constant component in a class it's an error, since packages may only
    // contain constant components and components can't be encapsulated.
    state := LookupState.ERROR(LookupState.NON_ENCAPSULATED());
    return;
  else
    state := LookupState.next(n, state, context);
  end if;

  (foundCref, foundScope, state) := match cref
    case Absyn.ComponentRef.CREF_IDENT() then (foundCref, foundScope, state);

    case Absyn.ComponentRef.CREF_QUAL()
      then lookupCrefInNode(cref.componentRef, n, isIterator, foundCref, foundScope, state, context);
  end match;
end lookupCrefInNode;

function resolveInnerCref
  "If given an outer node, resolves it to the corresponding inner node and
   collapses the given cref so that it refers to the correct node. The scope a
   cref is found in may also change if the inner is outside the scope found by
   lookupCref."
  input output InstNode node;
  input output ComponentRef cref;
  input output InstNode foundScope;
protected
  InstNode scope;
algorithm
  if InstNode.isInnerOuterNode(node) then
    // Resolve the outer node to its inner.
    node := InstNode.resolveInner(node);
    scope := InstNode.parent(node);

    // Removes parts of the cref until it's either empty or we find the parent of
    // the inner node. I.e. if we have a.b.c.d.e where e is outer and the inner e
    // is declared in b, then we remove d and c and stop at b to get a.b.e.
    while not ComponentRef.isEmpty(cref) loop
      if referenceEq(ComponentRef.node(cref), scope) then
        break;
      else
        cref := ComponentRef.rest(cref);
      end if;
    end while;

    // If the cref is now empty it means the inner was declared outside the
    // scope we found the first part of the cref in, so the found scope is
    // replaced with the scope of the inner.
    if ComponentRef.isEmpty(cref) then
      foundScope := scope;
    end if;
  end if;
end resolveInnerCref;

function generateInner
  "Generates an inner element given an outer one, or returns the already
   generated inner element if one has already been generated."
  input InstNode outerNode;
  input InstNode topScope;
  output InstNode innerNode;
protected
  InstNodeType node_ty;
  String name;
  Option<InstNode> inner_node_opt;
algorithm
  node_ty := InstNode.nodeType(topScope);

  () := match node_ty
    case InstNodeType.TOP_SCOPE()
      algorithm
        name := InstNode.name(outerNode);
        inner_node_opt := UnorderedMap.get(name, node_ty.generatedInners);

        if isSome(inner_node_opt) then
          // Found an already generated node, return it.
          SOME(innerNode) := inner_node_opt;
        else
          // Otherwise, generate a new inner node and add it to the cache.
          innerNode := makeInnerNode(outerNode);
          innerNode := InstNode.setNodeType(InstNodeType.GENERATED_INNER(), innerNode);
          UnorderedMap.add(name, innerNode, node_ty.generatedInners);
        end if;
      then
        ();

    else
      algorithm
        Error.terminate(getInstanceName() + " got invalid top node", sourceInfo());
      then
        fail();

  end match;
end generateInner;

function makeInnerNode
  "Returns a copy of the given node where the element definition has been
   changed to have the inner prefix."
  input output InstNode node;
algorithm
  node := match node
    local
      SCode.Element def;
      SCode.Prefixes prefs;
      Component comp;

      case InstNode.CLASS_NODE(definition = def as SCode.CLASS(prefixes = prefs))
        algorithm
          prefs.innerOuter := Absyn.INNER();
          def.prefixes := prefs;
          node.definition := def;
        then
          node;

      case InstNode.COMPONENT_NODE()
        algorithm
          comp := InstNode.component(node);

          (comp, def) := match comp
            case Component.COMPONENT_DEF(definition = def as SCode.COMPONENT(prefixes = prefs))
              algorithm
                prefs.innerOuter := Absyn.INNER();
                def.prefixes := prefs;
                comp.definition := def;
              then
                (comp, def);

            else
              algorithm
                Error.terminate(getInstanceName() + " got unknown component", sourceInfo());
              then
                fail();
          end match;
        then
          InstNode.replaceComponent(comp, InstNode.setDefinition(def, node));

      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown node", sourceInfo());
        then
          fail();
  end match;
end makeInnerNode;

function loadLibrary
  "Tries to load the default version of a library and add it to the top scope."
  input String name;
  input InstNode scope;
protected
  String version;
  list<ErrorTypes.TotalMessage> messages;
algorithm
  ErrorExt.setCheckpoint(getInstanceName());

  try
    true := Flags.getConfigBool(Flags.LOAD_MISSING_LIBRARIES);
    version := loadLibrary_work(name, scope);
    Error.addMessage(Error.NOTIFY_IMPLICIT_LOAD, {name, version});
    System.loadModelCallBack(name);
    ErrorExt.delCheckpoint(getInstanceName());
  else
    messages := ErrorExt.getCheckpointMessages();
    ErrorExt.delCheckpoint(getInstanceName());
    // Keep the errors in the files of the library, so only a library that does not exist is ignored.
    if List.any(messages, isFileError) then
      Error.addTotalMessages(messages);
    end if;
  end try;
end loadLibrary;

function isFileError
  input ErrorTypes.TotalMessage message;
  output Boolean res;
protected
  ErrorTypes.Severity severity;
  SourceInfo info;
algorithm
  ErrorTypes.TOTALMESSAGE(msg = ErrorTypes.MESSAGE(severity = severity), info = info) := message;
  res := match severity
    case ErrorTypes.ERROR() then not stringEmpty(info.fileName);
    else false;
  end match;
end isFileError;

function loadLibrary_work
  input String name;
  input InstNode scope;
  output String version = "(default)";
protected
  String modelica_path;
  Absyn.Program aprog;
  SCode.Element scls;
  Class cls;
  InstNode lib_node;
  list<InstNode> new_libs = {};
algorithm
  // Try to load the library.
  modelica_path := Settings.getModelicaPath(Testsuite.isRunning());
  (aprog, true) := BackendInterface.appendLibrary(Absyn.Path.IDENT(name), modelica_path);

  // Multiple libraries might have been loaded due to uses-annotations.
  // Create nodes for the ones not yet defined in the top scope.
  for c in aprog.classes loop
    try
      lookupLocalSimpleName(AbsynUtil.getClassName(c), scope);
    else
      scls := AbsynToSCode.translateClass(c);
      lib_node := InstNode.new(scls, scope);
      new_libs := lib_node :: new_libs;

      // If this is the library we were looking for, try to find out which
      // version it is so we can tell the user.
      if name == SCodeUtil.getElementName(scls) then
        try
          SOME(Absyn.Exp.STRING(value = version)) :=
            SCodeUtil.lookupElementAnnotationBinding(scls, "version");
        else
        end try;
      end if;
    end try;
  end for;

  // Append the new libraries to the scope.
  cls := InstNode.getClass(scope);
  cls := Class.classTreeApply(cls, function ClassTree.appendClasses(clsNodes = new_libs));
  InstNode.updateClass(cls, scope);
end loadLibrary_work;

annotation(__OpenModelica_Interface="nf_frontend");
end NFLookup;

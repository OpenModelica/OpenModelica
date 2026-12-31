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

encapsulated package NFInst
" file:        NFInst.mo
  package:     NFInst
  description: Instantiation
"

import Absyn;
import AbsynUtil;
import SCode;
import DAE;

import Builtin = NFBuiltin;
import Binding = NFBinding;
import Component = NFComponent;
import NFComponent.ComponentState;
import ComponentRef = NFComponentRef;
import ConnectBreakTree = NFConnectBreakTree;
import Dimension = NFDimension;
import Expression = NFExpression;
import Class = NFClass;
import NFInstNode.InstNode;
  import NFInstNode;
import MutableWeak;
import NFInstNode.InstNodeType;
import NFModifier.Modifier;
import NFModifier.ModifierScope;
import Operator = NFOperator;
import Equation = NFEquation;
import Statement = NFStatement;
import Type = NFType;
import Subscript = NFSubscript;
import Connector = NFConnector;
import Connection = NFConnection;
import Algorithm = NFAlgorithm;
import InstContext = NFInstContext;
import Attributes = NFAttributes;

protected
import Config;
import Array;
import Error;
import ErrorExt;
import FlagsUtil;
import Global;
import Flatten = NFFlatten;
import Connections = NFConnections;
import InstUtil = NFInstUtil;
import List;
import Lookup = NFLookup;
import BackendInterface;
import MetaModelica.Dangerous;
import Typing = NFTyping;
import ExecStat.{execStat,execStatReset};
import SCodeDump;
import SCodeUtil;
import System;
import Call = NFCall;
import Absyn.Path;
import NFClassTree.ClassTree;
import NFClassTree.ComponentInstArgs;
import NFSections.Sections;
import NFInstNode.CachedData;
import NFInstNode.NodeTree;
import UnitCheck = NFUnitCheck;
import Unit = NFUnit;
import NFPrefixes.*;
import Prefixes = NFPrefixes;
import NFFlatten.FunctionTree;
import ConvertDAE = NFConvertDAE;
import Scalarize = NFScalarize;
import Restriction = NFRestriction;
import ComplexType = NFComplexType;
import Package = NFPackage;
import NFPDEModelica;
import NFFunction.Function;
import FlatModel = NFFlatModel;
import ElementSource;
import SimplifyModel = NFSimplifyModel;
import StateMachineFlatten = NFStateMachineFlatten;
import Record = NFRecord;
import Variable = NFVariable;
import OperatorOverloading = NFOperatorOverloading;
import EvalConstants = NFEvalConstants;
import VerifyModel = NFVerifyModel;
import Structural = NFStructural;
import UnorderedMap;
import EvalFunction = NFEvalFunction;
import NFScriptVariables;
import NFScriptVariables.ScriptValue;
import MetaModelica.Dangerous.listReverseInPlace;

public

uniontype InstSettings
  record SETTINGS
    Boolean mergeExtendsSections  "Merge sections from extends clauses if true";
    Boolean resizableArrays       "Consider all arrays resizable if true";
  end SETTINGS;

  function create
    output InstSettings settings = SETTINGS(
      mergeExtendsSections  = true,
      resizableArrays       = Flags.getConfigBool(Flags.RESIZABLE_ARRAYS)
    );
  end create;
end InstSettings;

constant InstSettings DEFAULT_SETTINGS = InstSettings.SETTINGS(
    mergeExtendsSections = true,
    resizableArrays = false
  );

function Inst_makeTopNode
  input SCode.Program program;
  input SCode.Program annotationProgram;
  output InstNode topNode;
  external "C" topNode=Inst_makeTopNode(program, annotationProgram);
end Inst_makeTopNode;

function instClassInProgram
  "Instantiates a class given by its fully qualified path, with the result being
   a DAE."
  input Absyn.Path classPath;
  input SCode.Program program;
  input SCode.Program annotationProgram;
  input Boolean relaxedFrontend = false;
  input Boolean dumpFlat = false;
  output FlatModel flatModel;
  output FunctionTree functions;
  output String flatString "The flat model as a string if dumpFlat = true.";
algorithm
  System.reportProgress(-1, 3) "PHASE_INSTANTIATE";

  try
    (flatModel, functions, flatString) :=
      instClassInProgram2(classPath, program, annotationProgram, relaxedFrontend, dumpFlat);
  else
    System.reportProgress(-1, 0) "PHASE_IDLE";
    fail();
  end try;

  System.reportProgress(-1, 0) "PHASE_IDLE";
end instClassInProgram;

function instClassInProgram2
  input Absyn.Path classPath;
  input SCode.Program program;
  input SCode.Program annotationProgram;
  input Boolean relaxedFrontend;
  input Boolean dumpFlat;
  output FlatModel flatModel;
  output FunctionTree functions;
  output String flatString;
protected
  InstNode top, cls, inst_cls;
  InstContext.Type context;
  SCode.Program prog = program;
  InstSettings settings;
  list<Expression> constraints;
  list<tuple<String, Expression>> opt_attrs;
  list<String> evaluated;
algorithm
  resetGlobalFlags();
  context := if relaxedFrontend or Flags.getConfigBool(Flags.CHECK_MODEL) or InstContext.inApiMode() then
    NFInstContext.RELAXED else NFInstContext.NO_CONTEXT;

  if Flags.getConfigEnum(Flags.GRAMMAR) == Flags.PDEMODELICA then
    prog := NFPDEModelica.rewriteProgram(prog);
  end if;

  // Create a top scope from the given top-level classes.
  top := makeTopNode(prog, annotationProgram);

  // Look up the class to instantiate.
  cls := lookupRootClass(classPath, top, context);

  // If the class is a function (allowed with checkModel), do the usual function
  // handling to check that it's ok and return a dummy model since it won't be
  // used anyway.
  if SCodeUtil.isFunction(InstNode.definition(cls)) then
    (flatModel, functions, flatString) := instantiateRootFunction(cls, context);
    return;
  end if;

  // Instantiate the class.
  inst_cls := instantiateRootClass(cls, context);
  execStat("NFInst.instantiate(" + AbsynUtil.pathString(classPath) + ")");

  // create the settings from flags
  settings := InstSettings.create();

  // Must be done before instExpressions flattens away the extends nodes.
  (constraints, opt_attrs) := instOptimica(inst_cls, InstContext.set(context, NFInstContext.CLASS));

  // Instantiate expressions (i.e. anything that can contains crefs, like
  // bindings, dimensions, etc). This is done as a separate step after
  // instantiation to make sure that lookup is able to find the correct nodes.
  Error.checkCancel();
  instExpressions(inst_cls, context = context, settings = settings);
  execStat("NFInst.instExpressions");

  // Mark structural parameters.
  evaluated := updateImplicitVariability(inst_cls, Flags.isSet(Flags.EVAL_PARAM), context);
  execStat("NFInst.updateImplicitVariability");

  if not listEmpty(evaluated) then
    Error.addMessage(Error.EVALUATED_ZERO_COEFFICIENT, {stringDelimitList(listReverse(evaluated), ", ")});
  end if;

  // Type the class.
  Error.checkCancel();
  Typing.typeClass(inst_cls, context);

  // Flatten the model and evaluate constants in it.
  Error.checkCancel();
  flatModel := Flatten.flatten(inst_cls, classPath);
  flatModel := typeOptimica(constraints, opt_attrs, inst_cls, context, flatModel);
  flatModel := EvalConstants.checkBindingCycles(flatModel);
  flatModel := EvalConstants.evaluate(flatModel, context);

  InstUtil.dumpFlatModelDebug("eval", flatModel);

  // Do unit checking
  flatModel := UnitCheck.checkUnits(flatModel);

  // Apply simplifications to the model.
  if not Flags.getConfigBool(Flags.NO_SIMPLIFY) then
    flatModel := SimplifyModel.simplify(flatModel);
    InstUtil.dumpFlatModelDebug("simplify", flatModel);
  end if;

  // Flatten state machines to data-flow equations (MLS §17).
  flatModel := StateMachineFlatten.flatten(flatModel);
  InstUtil.dumpFlatModelDebug("stateMachineFlatten", flatModel);

  // Collect package constants that couldn't be substituted with their values
  // (e.g. because they where used with non-constant subscripts), and add them
  // to the model.
  flatModel := Package.collectConstants(flatModel);

  // Collect a tree of all functions that are still used in the flat model.
  functions := Flatten.collectFunctions(flatModel);
  Record.warnUntaggedExternalStructs(functions);

  if not Flags.isSet(Flags.NF_SCALARIZE) then
    flatModel.variables := list(Flatten.fillVariableBinding(v) for v in flatModel.variables);
  end if;

  // Dump the flat model to a string if dumpFlat = true and --baseModelicaOptions=scalarize is not set.
  if not Flags.isConfigFlagSet(Flags.BASE_MODELICA_OPTIONS, "scalarize") then
    flatString := if dumpFlat then InstUtil.dumpFlatModel(flatModel, functions) else "";
  end if;

  InstUtil.printStructuralParameters(flatModel);

  // Scalarize array components in the flat model.
  if Flags.isSet(Flags.NF_SCALARIZE) then
    flatModel := Scalarize.scalarize(flatModel);
  else
    // Remove empty arrays from variables
    flatModel.variables := List.filterOnFalse(flatModel.variables, Variable.isEmptyArray);
    flatModel.variables := list(Flatten.fillVectorizedVariableBinding(v) for v in flatModel.variables);
  end if;

  flatModel := InstUtil.replaceEmptyArrays(flatModel);
  InstUtil.dumpFlatModelDebug("scalarize", flatModel, functions);

  // Dump the flat model to a string if dumpFlat = true and --baseModelicaOptions=scalarize is set.
  if Flags.isConfigFlagSet(Flags.BASE_MODELICA_OPTIONS, "scalarize") then
    flatString := if dumpFlat then InstUtil.dumpFlatModel(flatModel, functions) else "";
  end if;

  if Flags.getConfigBool(Flags.NEW_BACKEND) then
    // Combine the binaries to multaries. For now only on new backend
    // since the old frontend and backend do not support it
    flatModel := SimplifyModel.combineBinaries(flatModel);
    execStat("combineBinaries");
    // try to replace calls with array constructors for the new backend
    flatModel.equations := Equation.mapExpList(flatModel.equations, function Expression.wrapCall(fun = function Call.toArrayConstructor(index_ptr = Pointer.create(1))));
    flatModel.variables := list(Variable.mapExp(var, function Expression.wrapCall(fun = function Call.toArrayConstructor(index_ptr = Pointer.create(1)))) for var in flatModel.variables);
    execStat("replaceArrayConstructors");
  end if;

  VerifyModel.verify(flatModel, InstNode.isPartial(inst_cls));

  (flatModel, functions) := InstUtil.expandSlicedCrefs(flatModel, functions);

  flatModel := InstUtil.combineSubscripts(flatModel);

  // propagate hide result attribute
  // ticket #4346
  flatModel.variables := list(Variable.propagateAnnotation("HideResult", false, true, var) for var in flatModel.variables);

  flatModel := FlatModel.removeNonTopLevelDirections(flatModel);

  if Flags.getConfigString(Flags.OBFUSCATE) == "protected" or
     Flags.getConfigString(Flags.OBFUSCATE) == "encrypted" then
    flatModel := FlatModel.obfuscate(flatModel);
  end if;

  clearCaches();
end instClassInProgram2;

function instClassForConnection
  "Instantiates a class given by its fully qualified path, with the result being
   a list of all connections."
  input Absyn.Path classPath;
  input SCode.Program program;
  input SCode.Program annotationProgram;
  output list<list<String>> connList = {};
protected
  Connections conns;
  InstNode top, cls, inst_cls;
  InstContext.Type context;
algorithm
  resetGlobalFlags();
  context := if Flags.getConfigBool(Flags.CHECK_MODEL) or InstContext.inApiMode() then
    NFInstContext.RELAXED else NFInstContext.NO_CONTEXT;

  // Create a top scope from the given top-level classes.
  top := makeTopNode(program, annotationProgram);

  // Look up the class to instantiate.
  cls := lookupRootClass(classPath, top, context);

  // Instantiate the class.
  inst_cls := instantiateRootClass(cls, context);

  // Instantiate expressions (i.e. anything that can contains crefs, like
  // bindings, dimensions, etc). This is done as a separate step after
  // instantiation to make sure that lookup is able to find the correct nodes.
  instExpressions(inst_cls, context = context, settings = DEFAULT_SETTINGS);

  // Type the class.
  Typing.typeClass(inst_cls, context);

  // Flatten the model and get connections
  conns := Flatten.flattenConnection(inst_cls, classPath);
  connList := Connections.toStringList(conns);

  clearCaches();
end instClassForConnection;

function resetGlobalFlags
  "Resets the global flags that the frontend uses."
algorithm
  if Flags.getConfigBool(Flags.NEW_BACKEND) then
    if not Flags.isSet(Flags.FORCE_SCALARIZE) then
      FlagsUtil.set(Flags.NF_SCALARIZE, false);
    end if;
    FlagsUtil.set(Flags.VECTORIZE_BINDINGS, true);
  end if;

  // gather here all the flags to disable expansion
  // and scalarization if -d=-nfScalarize is on
  if not Flags.isSet(Flags.NF_SCALARIZE) then
    // make sure we don't expand anything
    FlagsUtil.set(Flags.NF_EXPAND_OPERATIONS, false);
    FlagsUtil.set(Flags.NF_EXPAND_FUNC_ARGS, false);
  end if;

  System.setUsesCardinality(false);
  System.setHasOverconstrainedConnectors(false);
  System.setHasStreamConnectors(false);
  System.setHasPartialInstances(false);
end resetGlobalFlags;

function clearCaches
  "Clears global caches used by the instantiation."
algorithm
  EvalFunction.clearLibraryCache();
end clearCaches;

function lookupRootClass
  "Looks up the class to instantiate and marks it as a root node."
  input Absyn.Path path;
  input InstNode topScope;
  input InstContext.Type context;
  output InstNode clsNode;
protected
  InstContext.Type next_context;
  String last;
  ComplexType cty;
  NFInstNode.ScopeRef structor_ref;
algorithm
  next_context := InstContext.set(context, NFInstContext.RELAXED);

  ErrorExt.setCheckpoint(getInstanceName());
  try
    clsNode := Lookup.lookupClassName(path, topScope, next_context, Absyn.dummyInfo, checkAccessViolations = false);
    ErrorExt.delCheckpoint(getInstanceName());
  else
    // Allow lookup of structor functions in ExternalObject:s (to allow e.g.
    // checkModel on them). These are stored in the ComplexType of the node
    // instead of in the class tree like normal elements.
    try
      last := AbsynUtil.pathLastIdent(path);
      true := last == "constructor" or last == "destructor";
      clsNode := Lookup.lookupName(AbsynUtil.stripLast(path), topScope, next_context, checkAccessViolations = false);
      Type.COMPLEX(complexTy = cty) := InstNode.getType(clsNode);

      if last == "constructor" then
        ComplexType.EXTERNAL_OBJECT(constructor = structor_ref) := cty;
      else
        ComplexType.EXTERNAL_OBJECT(destructor = structor_ref) := cty;
      end if;
      clsNode := InstNode.borrow(structor_ref);
      ErrorExt.rollBack(getInstanceName());
    else
      ErrorExt.delCheckpoint(getInstanceName());
      fail();
    end try;
  end try;

  clsNode := InstUtil.mergeScalars(clsNode, path, isRootClass = true);
  checkInstanceRestriction(clsNode, path, context);
  clsNode := InstNode.makeRootClass(clsNode);
end lookupRootClass;

function instantiateRootClass
  input output InstNode clsNode;
  input InstContext.Type context;
  input Modifier mod = Modifier.NOMOD();
algorithm
  clsNode := instantiate(clsNode, mod, context = context);
  checkPartialClass(clsNode, context);

  insertGeneratedInners(clsNode, InstNode.topScope(clsNode), context);
end instantiateRootClass;

function instOptimica
  "Instantiates the Optimica constraint sections and class attributes of a
   class and the classes it extends."
  input InstNode node;
  input InstContext.Type context;
  input output list<Expression> constraints = {} "In reverse order.";
  input output list<tuple<String, Expression>> attributes = {};
protected
  InstNode cls_node = Class.lastBaseClass(node);
  list<SCode.ConstraintSection> constraint_sections;
  list<Absyn.NamedArg> class_attrs;
  Absyn.Exp exp;
  SourceInfo info = InstNode.info(cls_node);
algorithm
  for ext in ClassTree.getExtends(Class.classTree(InstNode.getClass(cls_node))) loop
    (constraints, attributes) := instOptimica(ext, context, constraints, attributes);
  end for;

  (constraint_sections, class_attrs) := match InstNode.definition(cls_node)
    case SCode.CLASS(classDef = SCode.PARTS(constraintLst = constraint_sections, clsattrs = class_attrs))
      then (constraint_sections, class_attrs);
    case SCode.CLASS(classDef = SCode.CLASS_EXTENDS(composition =
        SCode.PARTS(constraintLst = constraint_sections, clsattrs = class_attrs)))
      then (constraint_sections, class_attrs);
    else ({}, {});
  end match;

  for c in constraint_sections loop
    for e in c.constraints loop
      constraints := instExp(e, cls_node, context, info) :: constraints;
    end for;
  end for;

  for attr in class_attrs loop
    if not listMember(attr.argName, {"objective", "objectiveIntegrand", "startTime", "finalTime"}) then
      Error.addSourceMessage(Error.OPTIMICA_ERROR,
        {"Unknown class attribute " + attr.argName}, info);
      fail();
    end if;

    exp := attr.argValue;

    if attr.argName == "objective" then
      exp := AbsynUtil.traverseExp(exp, function replaceFinalTimeVariable(scope = cls_node, context = context), 0);
    end if;

    attributes := (attr.argName, instExp(exp, cls_node, context, info)) :: attributes;
  end for;
end instOptimica;

function replaceFinalTimeVariable
  "Replaces x(finalTime) in the objective with x, since the objective is always
   evaluated at the final time."
  input output Absyn.Exp exp;
  input output Integer dummy;
  input InstNode scope;
  input InstContext.Type context;
algorithm
  exp := match exp
    local
      Absyn.ComponentRef cref;
    case Absyn.CALL(function_ = cref, functionArgs = Absyn.FUNCTIONARGS(
        args = {Absyn.CREF(componentRef = Absyn.CREF_IDENT(name = "finalTime", subscripts = {}))}, argNames = {}))
      guard not isFunctionName(cref, scope, context)
      then Absyn.CREF(cref);
    else exp;
  end match;
end replaceFinalTimeVariable;

function isFunctionName
  input Absyn.ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  output Boolean isFunction;
algorithm
  try
    Lookup.lookupFunctionNameSilent(cref, scope, context);
    isFunction := true;
  else
    isFunction := false;
  end try;
end isFunctionName;

function typeOptimica
  input list<Expression> constraints;
  input list<tuple<String, Expression>> attributes;
  input InstNode node;
  input InstContext.Type context;
  input output FlatModel flatModel;
protected
  InstContext.Type eq_context = InstContext.set(context, NFInstContext.EQUATION);
  SourceInfo info = InstNode.info(node);
  Flatten.Prefix prefix = Flatten.Prefix.new(node);
  String name;
  Expression exp;
algorithm
  for e in constraints loop
    exp := Typing.typeExp(e, eq_context, info);
    flatModel.constraints := Flatten.flattenExp(exp, prefix, info) :: flatModel.constraints;
  end for;

  for attr in attributes loop
    (name, exp) := attr;
    exp := Typing.typeExp(exp, eq_context, info);
    flatModel.optimizationAttributes := (name, Flatten.flattenExp(exp, prefix, info)) :: flatModel.optimizationAttributes;
  end for;
  flatModel.optimizationAttributes := listReverseInPlace(flatModel.optimizationAttributes);
end typeOptimica;

function instantiateRootFunction
  input InstNode funcNode;
  input InstContext.Type context;
  output FlatModel flatModel;
  output FunctionTree functions;
  output String flatString = "";
algorithm
  Function.instFunctionNode(funcNode, context, InstNode.info(funcNode));
  functions := FunctionTree.new();

  for fn in Function.typeNodeCache(funcNode, context) loop
    functions := Flatten.flattenFunction(fn, functions);
  end for;

  flatModel := FlatModel.FLAT_MODEL(Absyn.Path.IDENT(InstNode.name(funcNode)), InstNode.restriction(funcNode),
    InstNode.isPartial(funcNode), {}, {}, {}, {}, {}, {}, {}, ElementSource.createElementSource(InstNode.info(funcNode)), 0);
end instantiateRootFunction;

function instantiate
  input output InstNode node;
  input Modifier mod = Modifier.NOMOD();
  input InstNode parent = InstNode.EMPTY_NODE();
  input InstContext.Type context;
  input Boolean instPartial = false "Whether to instantiate a partial class or not.";
algorithm
  node := expand(node, context);

  if instPartial or not InstNode.isPartial(node) or
     InstContext.inRelaxed(context) or InstContext.inRedeclared(context) then
    node := instClass(node, mod, NFAttributes.DEFAULT_ATTR, true, 0, 0, parent, context);
  end if;
end instantiate;

function expand
  input output InstNode node;
  input InstContext.Type context;
algorithm
  node := partialInstClass(node);
  node := expandClass(node, context);
end expand;

function makeTopNode
  "Creates an instance node from the given list of top-level classes."
  input list<SCode.Element> topClasses;
  input list<SCode.Element> annotationClasses;
  output InstNode topNode;
protected
  list<SCode.Element> top_classes;
  SCode.Element cls_elem, ann_package;
  Class cls;
  ClassTree elems;
  InstNodeType node_ty;
  InstNode ann_node;
  UnorderedMap<String, InstNode> generated_inners;
  MutableWeak.Roots roots;
algorithm
  //topNode := Inst_makeTopNode(topClasses, annotationClasses);

  top_classes := topClasses;

  if Flags.getConfigBool(Flags.BASE_MODELICA) then
    top_classes := NFBuiltinFuncs.BASE_MODELICA_POSITIVE_MAX_SIMPLE :: top_classes;
  end if;

  // Create a fake SCode.Element for the top scope, so we don't have to make the
  // definition in InstNode an Option only because of this node.
  cls_elem := SCode.CLASS("<top>", SCode.defaultPrefixes, SCode.NOT_ENCAPSULATED(),
    SCode.NOT_PARTIAL(), SCode.R_PACKAGE(),
    SCode.PARTS(top_classes, {}, {}, {}, {}, {}, {}, NONE()),
    SCode.COMMENT(NONE(), NONE()), Absyn.dummyInfo);

  // Make an InstNode for the top scope, to use as the parent of the top level elements.
  generated_inners := UnorderedMap.new<InstNode>(stringHashDjb2, stringEq);
  // The tree about to be built owns its identity cells; see TOP_SCOPE.roots.
  roots := MutableWeak.newRoots();
  node_ty := InstNodeType.TOP_SCOPE(InstNode.EMPTY_NODE(), generated_inners, roots);
  topNode := InstNode.newClass(cls_elem, InstNode.EMPTY_NODE(), node_ty);

  // Create a node for the builtin annotation classes. These should only be
  // accessible in annotations, so they're stored in a separate scope stored in
  // the node type for the top scope.
  ann_package := SCode.CLASS("<annotations>", SCode.defaultPrefixes, SCode.ENCAPSULATED(),
    SCode.NOT_PARTIAL(), SCode.R_PACKAGE(),
    SCode.PARTS(annotationClasses, {}, {}, {}, {}, {}, {}, NONE()),
    SCode.COMMENT(NONE(), NONE()), Absyn.dummyInfo);

  ann_node := InstNode.newClass(ann_package, topNode, InstNodeType.IMPLICIT_SCOPE());
  expand(ann_node, NFInstContext.NO_CONTEXT);
  // Mark annotations as builtin.
  cls := InstNode.getClass(ann_node);
  elems := Class.classTree(cls);
  ClassTree.mapClasses(elems, markBuiltinTypeNodes);
  cls := Class.setClassTree(elems, cls);
  ann_node := InstNode.updateClass(cls, ann_node);

  // Recreate the node type for the top scope to include the annotation node.
  // Note that this means that the annotation node will refer to a top scope
  // without an annotation node, which avoid loops during lookup.
  node_ty := InstNodeType.TOP_SCOPE(ann_node, generated_inners, roots);
  topNode := InstNode.setNodeType(node_ty, topNode);

  // Create a new class from the elements, and update the inst node with it.
  cls := Class.fromSCode(top_classes, false, topNode, NFClass.DEFAULT_PREFIXES);

  // Set the correct InstNodeType for classes with builtin annotation. This
  // could also be done when creating InstNodes, but only top-level classes
  // should have this annotation anyway.
  elems := Class.classTree(cls);
  ClassTree.mapClasses(elems, markBuiltinTypeNodesByAnnotation);

  // NFModelicaBuiltin has a dummy declaration of Clock to make sure no one can
  // declare another Clock class in the top scope, here we replace it with the
  // actual Clock node (which can't be defined in regular Modelica).
  ClassTree.replaceClass(NFBuiltin.CLOCK_NODE, elems);

  cls := Class.setClassTree(elems, cls);
  topNode := InstNode.updateClass(cls, topNode);

  // Root the top scope: everything below it refers to its enclosing scope
  // weakly, so nothing else keeps it alive.
  setGlobalRoot(Global.nfTopScope, {topNode});
  setGlobalRoot(Global.nbCreatedVars, {});
end makeTopNode;

function markBuiltinTypeNodes
  input output InstNode node;
algorithm
  node := InstNode.setNodeType(InstNodeType.BUILTIN_CLASS(), node);
end markBuiltinTypeNodes;

function markBuiltinTypeNodesByAnnotation
  input output InstNode node;
algorithm
  if SCodeUtil.hasBooleanNamedAnnotationInClass(InstNode.definition(node), "__OpenModelica_builtin") then
    node := InstNode.setNodeType(InstNodeType.BUILTIN_CLASS(), node);
  end if;
end markBuiltinTypeNodesByAnnotation;

function partialInstClass
  input output InstNode node;
protected
  Class c;
algorithm
  () := match InstNode.getClass(node)
    case Class.NOT_INSTANTIATED()
      algorithm
        c := partialInstClass2(InstNode.definition(node), node);
        node := InstNode.updateClass(c, node);
        c := Class.initImports(c, node);
        node := InstNode.updateClass(c, node);
      then
        ();

    else ();
  end match;
end partialInstClass;

function partialInstClass2
  input SCode.Element definition;
  input InstNode scope;
  output Class cls;
protected
  SCode.ClassDef cdef, ce_cdef;
  Type ty;
  Class.Prefixes prefs;
algorithm
  Error.assertion(SCodeUtil.elementIsClass(definition), getInstanceName() + " got non-class element", sourceInfo());
  SCode.CLASS(classDef = cdef) := definition;
  prefs := instClassPrefixes(definition);

  cls := match cdef
    // A long class definition, add its elements to a new scope.
    case SCode.PARTS()
      then Class.fromSCode(cdef.elementLst, false, scope, prefs);

    // A class extends, add its elements to a new scope.
    case SCode.CLASS_EXTENDS(composition = ce_cdef as SCode.PARTS())
      algorithm
        // Give a warning if the class extends is not declared as a redeclare.
        // This was not clarified until Modelica 3.4, so for now we just treat
        // all class extends like redeclares and give a warning about it.
        if not SCodeUtil.isElementRedeclare(definition) then
          Error.addSourceMessage(Error.CLASS_EXTENDS_MISSING_REDECLARE,
            {SCodeUtil.elementName(definition)}, SCodeUtil.elementInfo(definition));
        end if;
      then
        Class.fromSCode(ce_cdef.elementLst, true, scope, prefs);

    // An enumeration definition, add the literals to a new scope.
    case SCode.ENUMERATION()
      algorithm
        ty := makeEnumerationType(cdef.enumLst, scope);
      then
        Class.fromEnumeration(cdef.enumLst, ty, prefs, scope, SCodeUtil.elementInfo(definition));

    else Class.PARTIAL_CLASS(NFClassTree.EMPTY, Modifier.NOMOD(), Modifier.NOMOD(), prefs);
  end match;
end partialInstClass2;

function instClassPrefixes
  input SCode.Element cls;
  output Class.Prefixes prefixes;
protected
  SCode.Prefixes prefs;
algorithm
  prefixes := match cls
    case SCode.CLASS(
        encapsulatedPrefix = SCode.Encapsulated.NOT_ENCAPSULATED(),
        partialPrefix = SCode.Partial.NOT_PARTIAL(),
        prefixes = SCode.Prefixes.PREFIXES(
          finalPrefix = SCode.Final.NOT_FINAL(),
          innerOuter = Absyn.InnerOuter.NOT_INNER_OUTER(),
          replaceablePrefix = SCode.NOT_REPLACEABLE()))
      then NFClass.DEFAULT_PREFIXES;

    case SCode.CLASS(prefixes = prefs)
      then Class.Prefixes.PREFIXES(
        cls.encapsulatedPrefix,
        cls.partialPrefix,
        prefs.finalPrefix,
        prefs.innerOuter,
        prefs.replaceablePrefix);

  end match;
end instClassPrefixes;

function makeEnumerationType
  input list<SCode.Enum> literals;
  input InstNode scope;
  output Type ty;
protected
  list<String> lits;
  Absyn.Path path;
algorithm
  path := InstNode.scopePath(scope);
  lits := list(e.literal for e in literals);
  ty := Type.ENUMERATION(path, lits);
end makeEnumerationType;

function expandClass
  input output InstNode node;
  input InstContext.Type context;
algorithm
  node := match InstNode.getClass(node)
    case Class.PARTIAL_CLASS() then expandClass2(node, context);
    else node;
  end match;
end expandClass;

function expandClass2
  input output InstNode node;
  input InstContext.Type context;
protected
  SCode.Element def = InstNode.definition(node);
  SCode.ClassDef cdef;
  SourceInfo info;
  Option<InstUtil.MergeNameMap> name_map = NONE();
algorithm
  SCode.CLASS(classDef = cdef, info = info) := def;

  node := match cdef
    case SCode.PARTS()
      algorithm
        (node, name_map) := expandClassParts(def, node, context, info);

        if isSome(name_map) then
          InstUtil.mergeScalarsComponentBindings(node, Util.getOption(name_map));
        end if;
      then
        node;

    case SCode.CLASS_EXTENDS()
      algorithm
        (node, name_map) := expandClassParts(def, node, context, info);

        if isSome(name_map) then
          InstUtil.mergeScalarsComponentBindings(node, Util.getOption(name_map));
        end if;
      then
        node;

    // A short class definition, e.g. class A = B.
    case SCode.DERIVED()
      then match cdef.typeSpec
        case Absyn.TypeSpec.TCOMPLEX() then expandClassDerivedComplex(def, cdef, node, info);
        else expandClassDerived(def, cdef, node, context, info);
      end match;

    // Overloaded functions are normally handled separately in Function, but we might
    // get here through e.g. the interactive API. In that case just ignore them.
    case SCode.OVERLOAD() then node;

    // A partial derivative of a function, function df = der(f, x).
    // Treat it as a short class definition here,
    case SCode.PDER()
      then expandClassDerived(def,
         SCode.ClassDef.DERIVED(Absyn.TypeSpec.TPATH(cdef.functionPath, NONE()),
                                SCode.NOMOD(), SCode.defaultVarAttr),
         node, context, info);

    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown class:\n" + SCodeDump.unparseElementStr(def), sourceInfo());
      then
        fail();

  end match;
end expandClass2;

function expandClassParts
  input SCode.Element def;
  input output InstNode node;
  input InstContext.Type context;
  input SourceInfo info;
  output Option<InstUtil.MergeNameMap> nameMap;
protected
  Class cls;
  ClassTree cls_tree;
  Modifier mod, cc_mod;
  InstNode builtin_ext;
  Class.Prefixes prefs;
  Restriction res;
  InstUtil.MergeNameMap name_map;
algorithm
  cls := InstNode.getClass(node);
  // Change the class to an empty expanded class, to avoid instantiation loops.
  cls := Class.initExpandedClass(cls);
  node := InstNode.updateClass(cls, node);

  Class.EXPANDED_CLASS(elements = cls_tree, modifier = mod, ccMod = cc_mod, prefixes = prefs) := cls;

  if ClassTree.extendsCount(cls_tree) > 0 then
    name_map := InstUtil.makeMergeNameMap();
    builtin_ext := ClassTree.mapFoldExtends(cls_tree, function expandExtends(context = context, nameMap = name_map), InstNode.EMPTY_NODE());
    nameMap := if UnorderedMap.isEmpty(name_map) then NONE() else SOME(name_map);
  else
    builtin_ext := InstNode.EMPTY_NODE();
    nameMap := NONE();
  end if;

  if InstNode.name(builtin_ext) == "ExternalObject" then
    node := expandExternalObject(cls_tree, node);
  else
    res := Restriction.fromSCode(SCodeUtil.getClassRestriction(def));

    if not InstNode.isEmpty(builtin_ext) then
      checkBuiltinTypeExtends(builtin_ext, cls_tree, res, node);
    end if;

    cls_tree := ClassTree.expand(cls_tree);
    cls := Class.EXPANDED_CLASS(cls_tree, mod, cc_mod, prefs, res);
    node := InstNode.updateClass(cls, node);
  end if;
end expandClassParts;

function expandExtends
  input output InstNode ext;
  input output InstNode builtinExt = InstNode.EMPTY_NODE();
  input InstContext.Type context;
  input InstUtil.MergeNameMap nameMap;
protected
  SCode.Element def;
  Absyn.Path base_path;
  list<InstNode> base_nodes;
  InstNode scope, base_node;
  SCode.Mod smod;
  SourceInfo info;
algorithm
  if InstNode.isEmpty(ext) then
    return;
  end if;

  def := InstNode.definition(ext);

  () := match def
    case SCode.Element.EXTENDS(base_path, _, smod, _, info)
      algorithm
        // Look up the base class and expand it.
        scope := InstNode.parent(ext);
        base_nodes as (base_node :: _) := Lookup.lookupBaseClassName(base_path, scope, context, info);
        checkExtendsLoop(base_node, scope, base_path, info);
        checkReplaceableBaseClass(base_nodes, base_path, info);

        if InstNode.isRootClass(scope) and SCodeUtil.isEmptyMod(smod) and
           not SCodeUtil.isFunction(InstNode.definition(scope)) then
          base_node := InstUtil.mergeScalars(base_node, base_path, false, nameMap);
        end if;

        base_node := expand(base_node, context);

        ext := InstNode.setNodeType(
          InstNodeType.BASE_CLASS(InstNode.identityCell(scope), def, InstNode.nodeType(base_node)), base_node);

        // If the extended class is a builtin class, like Real or any type derived
        // from Real, then return it so we can handle it properly in expandClass.
        // We don't care if builtinExt is already SOME, since that's not legal and
        // will be caught by expandBuiltinExtends.
        if InstNode.isBuiltin(base_node) or Class.isBuiltin(InstNode.getClass(base_node)) then
          builtinExt := ext;
        else
          checkBaseClassKind(base_node, scope, base_path, info);
        end if;
      then
        ();

    else ();
  end match;
end expandExtends;

function checkExtendsLoop
  "Gives an error if a base node is in the process of being expanded itself,
   since that means we have an extends loop in the model."
  input InstNode node;
  input InstNode scope;
  input Absyn.Path path;
  input SourceInfo info;
protected
  InstNode parent, scope_cls;
algorithm
  () := match InstNode.getClass(node)
    // expand begins by changing the class to an EXPANDED_CLASS, but keeps the
    // class tree. So finding a PARTIAL_TREE here means the class is in the
    // process of being expanded.
    case Class.EXPANDED_CLASS(elements = ClassTree.PARTIAL_TREE())
      algorithm
        Error.addSourceMessage(Error.EXTENDS_LOOP,
          {AbsynUtil.pathString(path)}, info);
      then
        fail();

    else
      algorithm
        parent := scope;

        while not InstNode.isTopScope(parent) loop
          // The enclosing scope might be an instance of the base class, e.g. a
          // component of it, so compare the class definitions.
          scope_cls := if InstNode.isComponent(parent) then InstNode.classScope(parent) else parent;

          if InstNode.refEqual(parent, node) or
             (InstNode.isClass(scope_cls) and InstNode.isClass(node) and
              referenceEq(InstNode.definition(scope_cls), InstNode.definition(node))) then
            Error.addSourceMessage(Error.EXTENDS_LOOP,
              {AbsynUtil.pathString(path)}, info);
            fail();
          end if;

          parent := InstNode.parentScope(parent);
        end while;
      then
        ();

  end match;
end checkExtendsLoop;

function checkReplaceableBaseClass
  "Checks that all parts of a name used as a base class are transitively
   non-replaceable."
  input list<InstNode> baseClasses;
  input Absyn.Path basePath;
  input SourceInfo info;
protected
  Integer i = 0;
  String name;
  list<InstNode> rest;
algorithm
  for base in baseClasses loop
    i := i + 1;

    if SCodeUtil.isElementReplaceable(InstNode.definition(base)) then
      // The path might contain several classes with the same name, so mark the
      // class in the path string to make it clear which one we mean.
      if listLength(baseClasses) > 1 then
        rest := baseClasses;
        name := "";

        for j in 1:i-1 loop
          name := "." + InstNode.name(listHead(rest)) + name;
          rest := listRest(rest);
        end for;

        name := "<" + InstNode.name(listHead(rest)) + ">" + name;
        rest := listRest(rest);

        for n in rest loop
          name := InstNode.name(n) + "." + name;
        end for;
      else
        name := AbsynUtil.pathString(basePath);
      end if;

      Error.addMultiSourceMessage(Error.REPLACEABLE_BASE_CLASS,
        {InstNode.name(base), name}, {InstNode.info(base), info});
      fail();
    end if;
  end for;
end checkReplaceableBaseClass;

function checkBaseClassKind
  "Checks that a specialized class can extend another kind of class, see the
   table of MLS 3.7, section 7.1.3. Built-in types have their own check."
  input InstNode baseClass;
  input InstNode derivedClass;
  input Absyn.Path basePath;
  input SourceInfo info;
protected
  SCode.Restriction base, derived;
  Boolean valid;
algorithm
  base := SCodeUtil.getClassRestriction(InstNode.definition(baseClass));
  derived := SCodeUtil.getClassRestriction(InstNode.definition(derivedClass));

  valid := match (derived, base)
    case (_, SCode.Restriction.R_CLASS()) then true;
    case (SCode.Restriction.R_OPTIMIZATION(), _) then true;
    case (SCode.Restriction.R_MODEL(), SCode.Restriction.R_BLOCK()) then true;
    case (SCode.Restriction.R_MODEL(), SCode.Restriction.R_RECORD(isOperator = false)) then true;
    case (SCode.Restriction.R_BLOCK(), SCode.Restriction.R_RECORD(isOperator = false)) then true;
    case (SCode.Restriction.R_CONNECTOR(isExpandable = false), SCode.Restriction.R_TYPE()) then true;
    case (SCode.Restriction.R_CONNECTOR(isExpandable = false), SCode.Restriction.R_RECORD()) then true;
    case (SCode.Restriction.R_FUNCTION(functionRestriction = SCode.FunctionRestriction.FR_OPERATOR_FUNCTION()),
          SCode.Restriction.R_FUNCTION()) then true;
    case (SCode.Restriction.R_FUNCTION(),
          SCode.Restriction.R_FUNCTION(functionRestriction = SCode.FunctionRestriction.FR_OPERATOR_FUNCTION())) then false;
    case (SCode.Restriction.R_FUNCTION(), SCode.Restriction.R_FUNCTION()) then true;
    else SCodeUtil.restrictionEqual(derived, base);
  end match;

  if not valid then
    Error.addStrictMessage(Error.INVALID_BASE_CLASS_KIND,
      {SCodeDump.restrString(derived), InstNode.name(derivedClass), SCodeDump.restrString(base), AbsynUtil.pathString(basePath)}, info);
  end if;
end checkBaseClassKind;

function expandExternalObject
  input ClassTree clsTree;
  input output InstNode node;
protected
  ComplexType eo_ty;
  Class c;
algorithm
  // Construct the ComplexType for the external object.
  eo_ty := makeExternalObjectType(clsTree, node);
  // Construct the Class for the external object. We use an empty class
  // tree here, since the constructor and destructor is embedded in the
  // ComplexType instead. Using an empty class tree makes sure it's not
  // possible to call the constructor or destructor explicitly.
  c := Class.PARTIAL_BUILTIN(Type.COMPLEX(InstNode.identityCell(node), eo_ty), NFClassTree.EMPTY_FLAT,
    Modifier.NOMOD(), NFClass.DEFAULT_PREFIXES, Restriction.EXTERNAL_OBJECT());
  node := InstNode.updateClass(c, node);
end expandExternalObject;

function checkBuiltinTypeExtends
  input InstNode builtinExtends;
  input ClassTree tree;
  input Restriction res;
  input InstNode node;
algorithm
  // A class extending from a builtin type may not have other components or baseclasses.
  if ClassTree.componentCount(tree) > 0 or ClassTree.extendsCount(tree) > 1 then
    // ***TODO***: Find the invalid element and use its info to make the error
    //             message more accurate.
    Error.addSourceMessage(Error.BUILTIN_EXTENDS_INVALID_ELEMENTS,
      {InstNode.name(builtinExtends)}, InstNode.info(node));
    fail();
  end if;

  // Only a type or a connector may extend a type (MLS 3.7, section 7.1.3).
  if not (Restriction.isType(res) or Restriction.isNonexpandableConnector(res)) then
    Error.addSourceMessage(Error.RESTRICTION_VIOLATION,
      {InstNode.name(node), Restriction.toString(res), "type"}, InstNode.info(node));
    fail();
  end if;
end checkBuiltinTypeExtends;

function makeExternalObjectType
  "Constructs a ComplexType for an external object, and also checks that the
   external object declaration is valid."
  input ClassTree tree;
  input InstNode node;
  output ComplexType ty;
protected
  Absyn.Path base_path;
  InstNode constructor = InstNode.EMPTY_NODE(), destructor = InstNode.EMPTY_NODE();
algorithm
  ty := match tree
    case ClassTree.PARTIAL_TREE()
      algorithm
        // An external object may not contain components.
        for comp in tree.components loop
          if InstNode.isComponent(comp) then
            Error.addSourceMessage(Error.EXTERNAL_OBJECT_INVALID_ELEMENT,
              {InstNode.name(node), InstNode.name(comp)}, InstNode.info(comp));
            fail();
          end if;
        end for;

        // An external object may not contain extends other than the ExternalObject one.
        if arrayLength(tree.exts) > 1 then
          for ext in tree.exts loop
            if InstNode.name(ext) <> "ExternalObject" and
               ClassTree.recursiveElementCount(Class.classTree(InstNode.getClass(ext))) <> 0 then
              InstNode.CLASS_NODE(nodeType = InstNodeType.BASE_CLASS(definition =
                SCode.EXTENDS(baseClassPath = base_path))) := ext;
              Error.addSourceMessage(Error.EXTERNAL_OBJECT_INVALID_ELEMENT,
                {InstNode.name(node), "extends " + AbsynUtil.pathString(base_path)}, InstNode.info(ext));
              fail();
            end if;
          end for;
        end if;

        // An external object must have exactly two non-replaceable functions
        // called constructor and destructor.
        for cls in tree.classes loop
          () := match InstNode.name(cls)
            case "constructor" guard SCodeUtil.isFunction(InstNode.definition(cls))
              algorithm
                checkElementNotReplaceable(cls);
                constructor := cls;
              then
                ();

            case "destructor" guard SCodeUtil.isFunction(InstNode.definition(cls))
              algorithm
                checkElementNotReplaceable(cls);
                destructor := cls;
              then
                ();

            else
              algorithm
                // Found some other element => error.
                Error.addSourceMessage(Error.EXTERNAL_OBJECT_INVALID_ELEMENT,
                  {InstNode.name(node), InstNode.name(cls)}, InstNode.info(cls));
              then
                fail();

          end match;
        end for;

        if InstNode.isEmpty(constructor) then
          // The constructor is missing.
          Error.addSourceMessage(Error.EXTERNAL_OBJECT_MISSING_STRUCTOR,
            {InstNode.name(node), "constructor"}, InstNode.info(node));
          fail();
        end if;

        if InstNode.isEmpty(destructor) then
          // The destructor is missing.
          Error.addSourceMessage(Error.EXTERNAL_OBJECT_MISSING_STRUCTOR,
            {InstNode.name(node), "destructor"}, InstNode.info(node));
          fail();
        end if;
      then
        ComplexType.EXTERNAL_OBJECT(InstNode.scopeRef(constructor), InstNode.scopeRef(destructor));

  end match;
end makeExternalObjectType;

function checkElementNotReplaceable
  input InstNode node;
algorithm
  if SCodeUtil.isElementReplaceable(InstNode.definition(node)) then
    Error.addSourceMessage(Error.ELEMENT_REPLACEABLE_NOT_ALLOWED,
      {InstNode.name(node)}, InstNode.info(node));
    fail();
  end if;
end checkElementNotReplaceable;

function expandClassDerived
  input SCode.Element element;
  input SCode.ClassDef definition;
  input output InstNode node;
  input InstContext.Type context;
  input SourceInfo info;
protected
  Absyn.TypeSpec ty;
  InstNode ext_node;
  Class cls;
  Class.Prefixes prefs;
  SCode.Attributes sattrs;
  Attributes attrs;
  list<Dimension> dims;
  Modifier mod, cc_mod;
  Restriction res, ext_res;
algorithm
  SCode.DERIVED(typeSpec = ty, attributes = sattrs) := definition;

  // Look up the class that's being derived from and expand it.
  ext_node :: _ := Lookup.lookupBaseClassName(AbsynUtil.typeSpecPath(ty), InstNode.parent(node), context, info);

  // Check that the class isn't extending itself, i.e. class A = A.
  if referenceEq(ext_node, node) then
    Error.addSourceMessage(Error.RECURSIVE_SHORT_CLASS_DEFINITION,
      {InstNode.name(node), Dump.unparseTypeSpec(ty)}, info);
    fail();
  end if;

  ext_node := expand(ext_node, context);
  ext_node := InstNode.clone(ext_node);

  // Fetch the needed information from the class definition and construct a EXPANDED_DERIVED.
  cls := InstNode.getClass(node);
  prefs := Class.getPrefixes(cls);

  // A short class definition deriving from a partial class is itself partial.
  if not Class.Prefixes.isPartial(prefs) and InstNode.isPartial(ext_node) then
    prefs.partialPrefix := SCode.Partial.PARTIAL();
  end if;

  attrs := Attributes.fromDerivedSCode(sattrs);
  dims := list(Dimension.RAW_DIM(d, InstNode.scopeRef(InstNode.parent(node))) for d in AbsynUtil.typeSpecDimensions(ty));
  mod := Class.getModifier(cls);
  cc_mod := Class.getCCModifier(cls);

  res := Restriction.fromSCode(SCodeUtil.getClassRestriction(element));

  // A type may only be a predefined type, an enumeration or another type (MLS 3.7, section 4.7).
  if Restriction.isType(res) then
    () := match Class.restriction(InstNode.getClass(ext_node))
      case Restriction.CLOCK() then ();
      case Restriction.ENUMERATION() then ();
      case Restriction.TYPE() then ();
      case ext_res
        algorithm
          Error.addSourceMessage(Error.RESTRICTION_VIOLATION,
            {InstNode.name(ext_node), Restriction.toString(ext_res), "type"}, info);
        then
          fail();
    end match;
  end if;

  cls := Class.EXPANDED_DERIVED(ext_node, mod, cc_mod, listArray(dims), prefs, attrs, res);
  node := InstNode.updateClass(cls, node);
end expandClassDerived;

function expandClassDerivedComplex
  input SCode.Element element;
  input SCode.ClassDef definition;
  input output InstNode node;
  input SourceInfo info;
protected
  Absyn.Path ty_path;
  Class.Prefixes prefs;
  Type ty;
  Restriction res;
  Class cls;
algorithm
  SCode.DERIVED(typeSpec = Absyn.TypeSpec.TCOMPLEX(path = ty_path)) := definition;

  ty := match ty_path
    case Absyn.IDENT("polymorphic") then Type.POLYMORPHIC(InstNode.name(node));
    else
      algorithm
        Error.addSourceMessage(Error.LOOKUP_BASECLASS_ERROR,
          {AbsynUtil.pathString(ty_path), InstNode.scopeName(node)}, info);
      then
        fail();
  end match;

  cls := InstNode.getClass(node);
  prefs := Class.getPrefixes(cls);
  res := Restriction.fromSCode(SCodeUtil.getClassRestriction(element));
  cls := Class.PARTIAL_BUILTIN(ty, NFClassTree.EMPTY, Modifier.NOMOD(), prefs, res);
  node := InstNode.updateClass(cls, node);
end expandClassDerivedComplex;

function instClass
  input output InstNode node;
  input Modifier modifier;
  input output Attributes attributes = NFAttributes.DEFAULT_ATTR;
  input Boolean useBinding;
  input Integer instLevel;
  input Integer typeConfidence "confidence of the class's own modifiers, see classConfidence";
  input InstNode parent = InstNode.EMPTY_NODE();
  input InstContext.Type context;
protected
  Class cls;
  Modifier outer_mod;
algorithm
  Error.checkCancel();
  cls := InstNode.getClass(node);
  outer_mod := Class.getModifier(cls);

  // Give an error for modifiers such as (A = B), i.e. attempting to replace a
  // class without using redeclare.
  if Modifier.hasBinding(outer_mod) then
    Error.addSourceMessage(Error.MISSING_REDECLARE_IN_CLASS_MOD,
      {InstNode.name(node)}, Binding.getInfo(Modifier.binding(outer_mod)));
    fail();
  end if;

  (attributes, node) := instClassDef(cls, modifier, attributes, useBinding, node, parent, instLevel, typeConfidence, context);
end instClass;

function separateFunctionCache
  "The cached function of a functional input argument has the name of the
   argument, so it can't be shared by all arguments with the same type."
  input output InstNode node;
  input InstNode parent;
  input Restriction res;
algorithm
  if Restriction.isFunction(res) and InstNode.isComponent(parent) then
    node := InstNode.resetCaches(node);
  end if;
end separateFunctionCache;

function instClassDef
  input Class cls;
  input Modifier outerMod;
  input output Attributes attributes;
  input Boolean useBinding;
  input output InstNode node;
  input InstNode parent;
  input Integer instLevel;
  input Integer typeConfidence;
  input InstContext.Type context;
protected
  InstNode par, base_node;
  Class inst_cls;
  ClassTree cls_tree;
  Modifier mod, outer_mod;
  Restriction res;
  Type ty;
  Attributes attrs;
algorithm
  () := match cls
    case Class.EXPANDED_CLASS(restriction = res)
      algorithm
        // Skip instantiating the class tree if the class is a base class,
        // it has (hopefully) already been instantiated in that case.
        if InstNode.isBaseClass(node) then
          par := parent;
        else
          (node, par) := ClassTree.instantiate(node, parent);
          node := separateFunctionCache(node, parent, res);
        end if;

        updateComponentType(parent, node);
        attributes := Attributes.updateClassConnectorType(res, attributes);
        inst_cls as Class.EXPANDED_CLASS(elements = cls_tree) := InstNode.getClass(node);

        // Fetch modification on the class definition (for class extends).
        mod := instElementModifier(InstNode.definition(node), node, par, typeConfidence);
        mod := Modifier.propagate(mod, node, par);
        mod := Modifier.merge(mod, cls.ccMod);
        // Merge with any outer modifications.
        outer_mod := Modifier.propagate(cls.modifier, node, par);
        mod := Modifier.merge(outer_mod, mod);
        mod := markTypeModifier(mod, res, typeConfidence);
        mod := Modifier.merge(outerMod, mod);

        // Apply the modifiers of extends nodes.
        ClassTree.mapExtends(cls_tree,
          function modifyExtends(scope = par, instance = par, context = context, instLevel = instLevel));

        // Propagate the visibility of extends to their elements.
        ClassTree.mapExtends(cls_tree,
          function applyExtendsVisibility(visibility = ExtendsVisibility.PUBLIC));

        // Apply the modifiers of this scope.
        applyModifier(mod, cls_tree, node, context);

        // Apply element redeclares.
        ClassTree.mapRedeclareChains(cls_tree,
          function redeclareElements(instLevel = instLevel, context = context));

        // Redeclare classes with redeclare modifiers. Redeclared components could
        // also be handled here, but since each component is only instantiated once
        // it's more efficient to apply the redeclare when instantiating them instead.
        redeclareClasses(cls_tree, par, context, instLevel);

        // Instantiate the extends nodes.
        ClassTree.mapExtends(cls_tree,
          function instExtends(attributes = attributes, useBinding = useBinding,
                               instLevel = instLevel, context = context));

        // Instantiate local components.
        instLocalComponents(node, attributes, useBinding, instLevel + 1, context);

        // Remove duplicate elements.
        cls_tree := ClassTree.replaceDuplicates(cls_tree);
        ClassTree.checkDuplicates(cls_tree);
        InstNode.updateClass(Class.setClassTree(cls_tree, inst_cls), node);
        Restriction.checkClass(node, res, context);
      then
        ();

    case Class.EXPANDED_DERIVED()
      guard isInstancedClass(Class.lastBaseClass(cls.baseClass))
      algorithm
        node := reinstantiateClass(node, outerMod, attributes, useBinding, instLevel, typeConfidence, parent, context);
      then
        ();

    case Class.EXPANDED_DERIVED()
      algorithm
        (node, par) := ClassTree.instantiate(node, parent);
        node := separateFunctionCache(node, parent, cls.restriction);
        node := InstNode.setNodeType(InstNodeType.DERIVED_CLASS(InstNode.nodeType(node)), node);
        Class.EXPANDED_DERIVED(baseClass = base_node) := InstNode.getClass(node);

        // Merge outer modifiers and attributes.
        mod := instElementModifier(InstNode.definition(node), node, InstNode.rootParent(node), typeConfidence);
        mod := Modifier.propagate(mod, node, par);
        mod := Modifier.merge(mod, cls.ccMod);
        outer_mod := Modifier.propagate(cls.modifier, node, par);
        mod := Modifier.merge(outer_mod, mod);
        mod := markTypeModifier(mod, cls.restriction, typeConfidence);
        mod := Modifier.merge(outerMod, mod);
        attrs := Attributes.updateClassConnectorType(cls.restriction, cls.attributes);
        attributes := Attributes.mergeDerivedAttributes(attrs, attributes, parent);

        // Instantiate the base class and update the nodes.
        (base_node, attributes) := instClass(base_node, mod, attributes, useBinding, instLevel, typeConfidence, par, context);
        cls.baseClass := base_node;
        cls.attributes := attributes;
        cls.dims := arrayCopy(cls.dims);

        // Update the parent's type with the new class instance.
        node := InstNode.updateClass(cls, node);
        updateComponentType(parent, node);
      then
        ();

    case Class.PARTIAL_BUILTIN(restriction = Restriction.EXTERNAL_OBJECT())
      algorithm
        inst_cls := Class.INSTANCED_BUILTIN(cls.ty, cls.elements, cls.restriction);

        // External objects have nothing to modify, but call applyModifier
        // so we get an error message if there is a modifier anyway.
        applyModifier(outerMod, cls.elements, node, context);
        node := InstNode.replaceClass(inst_cls, node);
        updateComponentType(parent, node);
        instExternalObjectStructors(cls.ty, parent, context);
      then
        ();

    case Class.PARTIAL_BUILTIN(ty = ty, restriction = res)
      algorithm
        (node, par) := ClassTree.instantiate(node, parent);
        updateComponentType(parent, node);
        cls_tree := Class.classTree(InstNode.getClass(node));

        mod := instElementModifier(InstNode.definition(node), node, InstNode.parent(node), typeConfidence);
        mod := Modifier.merge(cls.modifier, mod);
        mod := markTypeModifier(mod, Restriction.TYPE(), typeConfidence);
        mod := Modifier.merge(outerMod, mod);
        applyModifier(mod, cls_tree, node, context);

        inst_cls := Class.INSTANCED_BUILTIN(ty, cls_tree, res);
        node := InstNode.updateClass(inst_cls, node);
      then
        ();

    // If a class has an instance of a encapsulating class, then the encapsulating
    // class will have been fully instantiated to allow lookup in it. This is a
    // rather uncommon case hopefully, so in that case just reinstantiate the class.
    case Class.INSTANCED_CLASS()
      algorithm
        node := reinstantiateClass(node, outerMod, attributes, useBinding, instLevel, typeConfidence, parent, context);
      then
        ();

    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown class.", sourceInfo());
      then
        ();

  end match;
end instClassDef;

function reinstantiateClass
  input output InstNode node;
  input Modifier outerMod;
  input Attributes attributes;
  input Boolean useBinding;
  input Integer instLevel;
  input Integer typeConfidence;
  input InstNode parent;
  input InstContext.Type context;
algorithm
  node := InstNode.replaceClass(Class.NOT_INSTANTIATED(), node);
  node := InstNode.reidentify(node);
  node := InstNode.setNodeType(InstNodeType.NORMAL_CLASS(), node);
  node := expand(node, context);
  node := instClass(node, outerMod, attributes, useBinding, instLevel, typeConfidence, parent, context);
  updateComponentType(parent, node);
end reinstantiateClass;

function isInstancedClass
  input InstNode node;
  output Boolean res;
algorithm
  res := match InstNode.getClass(node)
    case Class.INSTANCED_CLASS() then true;
    else false;
  end match;
end isInstancedClass;

function updateComponentType
  "Sets the class instance of a component node."
  input output InstNode component;
  input InstNode cls;
algorithm
  if InstNode.isComponent(component) then
    component := InstNode.componentApply(component, Component.setClassInstance, cls);
  end if;
end updateComponentType;

function instExternalObjectStructors
  "Instantiates the constructor and destructor for an ExternalObject class."
  input Type ty;
  input InstNode parent;
  input InstContext.Type context;
protected
  InstNode constructor, destructor, par;
  NFInstNode.ScopeRef con_ref, de_ref;
  SourceInfo info;
algorithm
  // The constructor and destructor have function parameters that are instances
  // of the external object class, and we instantiate the structors when we
  // instantiate such instances. To break that loop we check that we're not
  // inside the external object class before instantiating the structors.
  par := InstNode.parent(InstNode.parent(parent));

  if not (InstNode.isClass(par) and Class.isExternalObject(InstNode.getClass(par))) then
    Type.COMPLEX(complexTy = ComplexType.EXTERNAL_OBJECT(con_ref, de_ref)) := ty;
    constructor := InstNode.borrow(con_ref);
    destructor := InstNode.borrow(de_ref);
    info := InstNode.info(parent);
    Function.instFunctionNode(constructor, context, info);
    Function.instFunctionNode(destructor, context, info);
  end if;
end instExternalObjectStructors;

function instPackage
  "This function instantiates a package given a package node. If the package has
   already been instantiated, then the cached instance from the node is
   returned. Otherwise the node is instantiated, the instance is added to the
   node's cache, and the instantiated node is returned."
  input output InstNode node;
  input InstContext.Type context;
protected
  CachedData cache;
  InstNode inst;
  import NFInstNode.PackageCacheState;
  PackageCacheState state;
  Option<InstNode> alias;
algorithm
  cache := InstNode.getPackageCache(node);

  // Check which state the cached package is in, if any.
  (inst, state) := match cache
    case CachedData.PACKAGE() then (InstNode.fromHandle(cache.instance), cache.state);
    else (node, PackageCacheState.NOT_INITIALIZED);
  end match;

  // If the package is already fully instantiated then we don't need to do anything.
  if state == PackageCacheState.INSTANTIATED then
    node := inst;
    return;
  end if;

  // If we're currently trying to instantiate this package then return it
  // unchanged to avoid an instantiation loop.
  if state == PackageCacheState.PROCESSING then
    node := inst;
    return;
  end if;

  if state == PackageCacheState.NOT_INITIALIZED then
    alias := packageAlias(node, context);

    if isSome(alias) then
      SOME(inst) := alias;
      InstNode.setPackageCache(node, inst, PackageCacheState.INSTANTIATED);
      node := inst;
      return;
    end if;
  end if;

  // Otherwise we need to at least partially instantiate the package.
  if state < PackageCacheState.PARTIALLY_INSTANTIATED then
    InstNode.setPackageCache(node, node, PackageCacheState.PROCESSING);
    inst := instantiate(node, context = context);
    InstNode.setPackageCache(node, inst, PackageCacheState.PARTIALLY_INSTANTIATED);
  end if;

  // If the package isn't partial we also instantiate expressions in it,
  // except when doing lookup for API functions that only care about looking up classes.
  if state < PackageCacheState.INSTANTIATED and not InstContext.inFastLookup(context) and
     (not InstNode.isPartial(inst) or InstContext.inRelaxed(context)) then
    InstNode.setPackageCache(node, inst, PackageCacheState.INSTANTIATED);
    instExpressions(inst, context = InstContext.packageContext(context), settings = DEFAULT_SETTINGS);
  end if;

  node := inst;
end instPackage;

function packageAlias
  "Returns the instance of the aliased package if the given node is a plain
   alias for another package, i.e. 'package P = A.B' without modifications of
   its own, which includes the common 'redeclare package Medium = A.B'. Such an
   alias contains exactly what A.B contains, so A.B's shared instance can be
   used instead of instantiating a copy of it per alias."
  input InstNode node;
  input InstContext.Type context;
  output Option<InstNode> aliasInst;
protected
  Class cls;
  Absyn.Path path;
  InstNode base;
algorithm
  aliasInst := match (InstNode.definition(node), InstNode.getClass(node))
    case (SCode.CLASS(restriction = SCode.Restriction.R_PACKAGE(),
                      partialPrefix = SCode.Partial.NOT_PARTIAL(),
                      classDef = SCode.ClassDef.DERIVED(
                        typeSpec = Absyn.TypeSpec.TPATH(path = path, arrayDim = NONE()),
                        modifications = SCode.Mod.NOMOD())),
           cls as Class.PARTIAL_CLASS())
      guard Modifier.isEmpty(cls.modifier) and Modifier.isEmpty(cls.ccMod)
      algorithm
        base :: _ := Lookup.lookupBaseClassName(path, InstNode.parent(node), context, InstNode.info(node));
      then
        if isAliasablePackage(base) and not referenceEq(base, node) then
          SOME(instPackage(base, context)) else NONE();

    else NONE();
  end match;
end packageAlias;

function isAliasablePackage
  input InstNode node;
  output Boolean aliasable;
algorithm
  aliasable := match node
    case InstNode.CLASS_NODE(definition = SCode.CLASS(
        restriction = SCode.Restriction.R_PACKAGE(),
        partialPrefix = SCode.Partial.NOT_PARTIAL()))
      then true;
    else false;
  end match;
end isAliasablePackage;

function modifyExtends
  input output InstNode extendsNode;
  input InstNode scope;
  input InstNode instance;
  input InstContext.Type context;
  input Integer instLevel;
protected
  SCode.Element elem;
  Modifier ext_mod, cls_mod;
  InstNode ext_node;
  SourceInfo info;
  Class cls;
  ClassTree cls_tree;
algorithm
  cls := InstNode.getClass(extendsNode);
  cls_tree := Class.classTree(cls);

  // Create a modifier from the extends.
  InstNodeType.BASE_CLASS(definition = elem) := InstNode.nodeType(extendsNode);
  // Get the modifiers from both the extends clause and the extended class
  // (which can be a short class definition with a modifier).
  ext_mod := Modifier.fromElement(elem, scope, instLevel);
  cls_mod := derivedClassModifier(extendsNode, instLevel);
  // A modifier on the extends clause overrides the one from the class.
  ext_mod := Modifier.merge(ext_mod, cls_mod);
  // An outer modifier overrides both the others.
  ext_mod := Modifier.merge(InstNode.getModifier(extendsNode), ext_mod);

  if Class.isType(cls) then
    ext_mod := Modifier.propagate(ext_mod, extendsNode, instance);
  end if;

  if not Class.isBuiltin(cls) then
    // The extends clauses of a short class definition belong to the class it's
    // derived from.
    ClassTree.mapExtends(cls_tree,
      function modifyExtends(scope = Class.lastBaseClass(extendsNode), instance = instance,
        context = context, instLevel = instLevel));

    () := match elem
      case SCode.EXTENDS()
        algorithm
          // TODO: Lookup the base class and merge its modifier.
          ext_node :: _ := Lookup.lookupBaseClassName(elem.baseClassPath, scope, context, elem.info);

          // Finding a different element than before expanding extends
          // (probably an inherited element) is an error.
          if not referenceEq(InstNode.definition(extendsNode), InstNode.definition(ext_node)) and
             not Flags.isSet(Flags.MERGE_COMPONENTS) then
            Error.addMultiSourceMessage(Error.FOUND_OTHER_BASECLASS,
              {AbsynUtil.pathString(elem.baseClassPath)},
              {InstNode.info(extendsNode), InstNode.info(ext_node)});
            fail();
          end if;
        then
          ();

      // Class extends?
      case SCode.CLASS()
        then ();
    end match;
  end if;

  applyModifier(ext_mod, cls_tree, extendsNode, context);
end modifyExtends;

function derivedClassModifier
  "Returns the modifiers of a chain of short class definitions, e.g. the
   (x = 1) in model M2 = M(x = 1)."
  input InstNode node;
  input Integer instLevel;
  output Modifier mod;
algorithm
  mod := match InstNode.getClass(node)
    local
      InstNode base_node;

    case Class.EXPANDED_DERIVED(baseClass = base_node)
      then Modifier.merge(
        Modifier.fromElement(InstNode.definition(node), InstNode.parentScope(node), instLevel),
        derivedClassModifier(base_node, instLevel));

    else Modifier.NOMOD();
  end match;
end derivedClassModifier;

type ExtendsVisibility = enumeration(PUBLIC, DERIVED_PROTECTED, PROTECTED);

function applyExtendsVisibility
  input output InstNode node;
  input ExtendsVisibility visibility;
protected
  Class cls;
  ClassTree cls_tree;
  ExtendsVisibility vis = visibility;
algorithm
  cls := InstNode.getClass(node);

  () := match cls
    case Class.EXPANDED_CLASS(elements = cls_tree as ClassTree.INSTANTIATED_TREE())
      algorithm
        if vis == ExtendsVisibility.PUBLIC and InstNode.isProtectedBaseClass(node) or
           vis == ExtendsVisibility.DERIVED_PROTECTED then
          vis := ExtendsVisibility.PROTECTED;
        end if;

        // Protect components and classes if the extends is protected, except
        // if they've already been protected by an extends higher up.
        if vis == ExtendsVisibility.PROTECTED and visibility <> ExtendsVisibility.PROTECTED then
          for c in cls_tree.classes loop
            Mutable.update(c, InstNode.protectClass(Mutable.access(c)));
          end for;

          for c in cls_tree.components loop
            Mutable.update(c, InstNode.protectComponent(Mutable.access(c)));
          end for;
        end if;

        ClassTree.mapExtends(cls_tree, function applyExtendsVisibility(visibility = vis));
      then
        ();

    case Class.EXPANDED_DERIVED()
      algorithm
        if vis == ExtendsVisibility.PUBLIC and InstNode.isProtectedBaseClass(node) then
          vis := ExtendsVisibility.DERIVED_PROTECTED;
        end if;

        cls.baseClass := applyExtendsVisibility(cls.baseClass, vis);
        node := InstNode.updateClass(cls, node);
      then
        ();

    else ();
  end match;
end applyExtendsVisibility;

function instExtends
  input output InstNode node;
  input Attributes attributes;
  input Boolean useBinding;
  input Integer instLevel;
  input InstContext.Type context;
protected
  Class cls, inst_cls;
  ClassTree cls_tree;
algorithm
  cls := InstNode.getClass(node);

  () := match cls
    case Class.EXPANDED_CLASS(elements = cls_tree as ClassTree.INSTANTIATED_TREE())
      algorithm
        ClassTree.mapExtends(cls_tree,
          function instExtends(attributes = attributes, useBinding = useBinding,
                               instLevel = instLevel, context = context));

        instLocalComponents(node, attributes, useBinding, instLevel, context);
      then
        ();

    case Class.EXPANDED_DERIVED()
      algorithm
        cls.baseClass := instExtends(cls.baseClass, attributes, useBinding, instLevel, context);
        node := InstNode.updateClass(cls, node);
      then
        ();

    case Class.PARTIAL_BUILTIN()
      algorithm
        inst_cls := Class.INSTANCED_BUILTIN(cls.ty, cls.elements, cls.restriction);
        node := InstNode.updateClass(inst_cls, node);
      then
        ();

    else ();
  end match;
end instExtends;

function applyModifier
  "Applies a modifier in the given scope, by splitting the modifier and merging
   each part with the relevant element in the scope."
  input Modifier modifier;
  input output ClassTree cls;
  input InstNode parent;
  input InstContext.Type context;
protected
  list<Modifier> mods;
  list<Mutable<InstNode>> node_ptrs;
  InstNode node;
  Boolean found;
algorithm
  // Split the modifier into a list of submodifiers.
  mods := Modifier.toList(modifier);

  if listEmpty(mods) then
    return;
  end if;

  () := match cls
    case ClassTree.FLAT_TREE()
      algorithm
        for mod in mods loop
          try
            node := ClassTree.lookupElement(Modifier.name(mod), cls);
            InstNode.componentApply(node, Component.mergeModifier, mod);
          else
            Error.addSourceMessage(Error.MISSING_MODIFIED_ELEMENT,
              {Modifier.name(mod), InstNode.name(parent)}, Modifier.info(mod));

            if not InstContext.inInstanceAPI(context) then
              fail();
            end if;
          end try;
        end for;
      then
        ();

    else
      algorithm
        for mod in mods loop
          // Look up the node(s) to modify. Might be several in case of duplicate inherited elements.
          try
            node_ptrs := ClassTree.lookupElementsPtr(Modifier.name(mod), cls);
          else
            node_ptrs := {};
          end try;

          found := false;

          // Apply the modifier to each found node.
          for node_ptr in node_ptrs loop
            node := Mutable.access(node_ptr);

            if InstNode.isEmpty(node) then
              // Component removed by 'break'.
              continue;
            end if;

            found := true;
            node := InstNode.resolveOuter(node);

            if InstNode.isProtected(node) and not (InstNode.isExtends(parent) or InstNode.isBaseClass(parent)) then
              Error.addMultiSourceMessage(Error.NF_MODIFY_PROTECTED,
                {InstNode.name(node), Modifier.toString(mod)}, {Modifier.info(mod), InstNode.info(node)});

              if InstContext.inInstanceAPI(context) then
                continue;
              else
                fail();
              end if;
            end if;

            if InstNode.isOnlyOuter(node) then
              Error.addSourceMessage(Error.OUTER_ELEMENT_MOD,
                {Modifier.toString(mod, printName = false), Modifier.name(mod)},
                Modifier.info(mod));

              if InstContext.inInstanceAPI(context) then
                continue;
              else
                fail();
              end if;
            end if;

            if InstNode.isComponent(node) then
              InstNode.componentApply(node, Component.mergeModifier, mod);
            else
              partialInstClass(node);
              node := InstNode.replaceClass(Class.mergeModifier(mod, InstNode.getClass(node)), node);
              node := InstNode.clearPackageCache(node);
              Mutable.update(node_ptr, node);
            end if;
          end for;

          if not found and not InstContext.inInstanceAPI(context) then
            Error.addSourceMessage(Error.MISSING_MODIFIED_ELEMENT,
              {Modifier.name(mod), InstNode.name(parent)}, Modifier.info(mod));
            fail();
          end if;
        end for;
      then
        ();

  end match;
end applyModifier;

function redeclareClasses
  input output ClassTree tree;
  input InstNode parent;
  input InstContext.Type context;
  input Integer instLevel;
protected
  InstNode cls_node, redecl_node;
  Class cls;
  Modifier mod, inner_mod, cc_mod;
algorithm
  () := match tree
    case ClassTree.INSTANTIATED_TREE()
      algorithm
        for cls_ptr in tree.classes loop
          cls_node := Mutable.access(cls_ptr);
          cls := InstNode.getClass(InstNode.resolveOuter(cls_node));
          mod := Class.getModifier(cls);

          if Modifier.isRedeclare(mod) then
            Modifier.REDECLARE(element = redecl_node, innerMod = inner_mod, outerMod = mod, constrainingMod = cc_mod) := mod;
            cc_mod := Modifier.merge(cc_mod, inner_mod);
            cc_mod := getConstrainingMod(InstNode.definition(cls_node), parent, cc_mod, instLevel);
            cls_node := redeclareClass(redecl_node, cls_node, mod, cc_mod, instLevel, context);
            Mutable.update(cls_ptr, cls_node);
          end if;
        end for;
      then
        ();

    else ();
  end match;
end redeclareClasses;

function redeclareElements
  input list<Mutable<InstNode>> chain;
  input Integer instLevel;
  input InstContext.Type context;
protected
  InstNode node;
  Mutable<InstNode> node_ptr;
algorithm
  node := Mutable.access(listHead(chain));
  node_ptr := listHead(chain);

  if InstNode.isClass(node) then
    for cls_ptr in listRest(chain) loop
      node_ptr := redeclareClassElement(cls_ptr, node_ptr, instLevel, context);
    end for;
    node := Mutable.access(node_ptr);
  else
    for comp_ptr in listRest(chain) loop
      node_ptr := redeclareComponentElement(comp_ptr, node_ptr, instLevel, context);
    end for;
    node := Mutable.access(node_ptr);
  end if;

  for cls_ptr in chain loop
    Mutable.update(cls_ptr, node);
  end for;
end redeclareElements;

function redeclareClassElement
  input Mutable<InstNode> redeclareCls;
  input Mutable<InstNode> replaceableCls;
  input Integer instLevel;
  input InstContext.Type context;
  output Mutable<InstNode> outCls;
protected
  InstNode rdcl_node, repl_node;
algorithm
  rdcl_node := Mutable.access(redeclareCls);
  repl_node := Mutable.access(replaceableCls);
  rdcl_node := redeclareClass(rdcl_node, repl_node, Modifier.NOMOD(), Modifier.NOMOD(), instLevel, context);
  outCls := Mutable.create(rdcl_node);
end redeclareClassElement;

function redeclareComponentElement
  input Mutable<InstNode> redeclareComp;
  input Mutable<InstNode> replaceableComp;
  input Integer instLevel;
  input InstContext.Type context;
  output Mutable<InstNode> outComp;
protected
  InstNode rdcl_node, repl_node;
algorithm
  rdcl_node := Mutable.access(redeclareComp);
  repl_node := Mutable.access(replaceableComp);
  instComponent(repl_node, NFAttributes.DEFAULT_ATTR, Modifier.NOMOD(), true, instLevel, context);
  redeclareComponent(rdcl_node, repl_node, Modifier.NOMOD(), Modifier.NOMOD(), {}, NFAttributes.DEFAULT_ATTR, rdcl_node, true, instLevel, context);
  outComp := Mutable.create(rdcl_node);
end redeclareComponentElement;

function redeclareClass
  input InstNode redeclareNode;
  input InstNode originalNode;
  input Modifier outerMod;
  input Modifier constrainingMod;
  input Integer instLevel;
  input InstContext.Type context;
  output InstNode redeclaredNode;
protected
  InstNode orig_node;
  Class orig_cls, rdcl_cls, new_cls;
  Class.Prefixes prefs;
  InstNodeType node_ty;
  Modifier mod;
  Option<InstNode> orig_opt;
  ClassTree cls_tree;
algorithm
  // Check that the redeclare element is actually a class.
  if not InstNode.isClass(redeclareNode) then
    Error.addMultiSourceMessage(Error.INVALID_REDECLARE_AS,
      {InstNode.typeName(originalNode), InstNode.name(originalNode), InstNode.typeName(redeclareNode)},
      {InstNode.info(redeclareNode), InstNode.info(originalNode)});
    fail();
  end if;

  if not InstContext.inInstanceAPI(context) then
    if SCodeUtil.finalBool(SCodeUtil.prefixesFinal(SCodeUtil.elementPrefixes(InstNode.definition(originalNode)))) then
      Error.addMultiSourceMessage(Error.INVALID_REDECLARE, {"final", "class", InstNode.name(originalNode)},
        {InstNode.info(originalNode), InstNode.info(redeclareNode)});
      fail();
    end if;

    if not (InstNode.isReplaceable(originalNode) or
            SCodeUtil.isClassExtends(InstNode.definition(redeclareNode)) or
            isSameTypeRedeclare(InstNode.definition(originalNode), InstNode.definition(redeclareNode))) then
      Error.addMultiSourceMessage(Error.REDECLARE_NON_REPLACEABLE, {InstNode.name(originalNode)},
        {InstNode.info(originalNode), InstNode.info(redeclareNode)});
      fail();
    end if;
  end if;

  partialInstClass(originalNode);
  orig_cls := InstNode.getClass(originalNode);
  partialInstClass(redeclareNode);
  rdcl_cls := InstNode.getClass(redeclareNode);

  mod := Class.getModifier(rdcl_cls);
  //mod := Modifier.merge(mod, constrainingMod);
  mod := Modifier.merge(outerMod, mod);

  prefs := Attributes.mergeRedeclaredClassPrefixes(Class.getPrefixes(orig_cls),
    Class.getPrefixes(rdcl_cls), redeclareNode);

  if SCodeUtil.isClassExtends(InstNode.definition(redeclareNode)) then
    orig_node := expand(originalNode, context);
    orig_cls := InstNode.getClass(orig_node);

    new_cls := match rdcl_cls
      // Class extends of a builtin type. Not very useful, but technically allowed
      // if the redeclaring class is empty.
      case Class.PARTIAL_CLASS() guard Class.isBuiltin(orig_cls)
        algorithm
          if not SCodeUtil.isEmptyClassDef(SCodeUtil.getClassDef(InstNode.definition(redeclareNode))) then
            // Class extends of a builtin type is only allowed if the extending class is empty,
            // otherwise it violates the rules of extending a builtin type.
            Error.addSourceMessage(Error.BUILTIN_EXTENDS_INVALID_ELEMENTS,
            {InstNode.name(redeclareNode)}, InstNode.info(redeclareNode));
            fail();
          end if;
        then
          Class.setPrefixes(prefs, orig_cls);

      // Class extends of a normal class.
      case Class.PARTIAL_CLASS()
        algorithm
          node_ty := InstNodeType.BASE_CLASS(InstNode.identityCell(InstNode.parent(orig_node)),
            InstNode.definition(orig_node), InstNode.nodeType(orig_node));
          orig_node := InstNode.setNodeType(node_ty, orig_node);
          cls_tree := ClassTree.setClassExtends(orig_node, rdcl_cls.elements);
        then
          Class.PARTIAL_CLASS(cls_tree, mod, constrainingMod, prefs);

      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown classes", sourceInfo());
        then
          fail();
    end match;
  else
    new_cls := match (orig_cls, rdcl_cls)
      case (Class.PARTIAL_BUILTIN(), _)
        then redeclareEnum(rdcl_cls, orig_cls, prefs, mod, redeclareNode, originalNode, context);

      case (_, Class.PARTIAL_CLASS())
        then Class.PARTIAL_CLASS(rdcl_cls.elements, mod, constrainingMod, prefs);

      else
        algorithm
          Error.terminate(getInstanceName() + " got unknown classes", sourceInfo());
        then
          fail();
    end match;
  end if;

  orig_opt := if InstContext.inInstanceAPI(context) then SOME(originalNode) else NONE();

  redeclaredNode := InstNode.replaceClass(new_cls, redeclareNode);
  redeclaredNode := inheritInnerOuter(prefs, redeclaredNode);
  node_ty := InstNodeType.REDECLARED_CLASS(InstNode.scopeRef(InstNode.parent(originalNode)), InstNode.nodeType(originalNode), orig_opt, instLevel);
  redeclaredNode := InstNode.setNodeType(node_ty, redeclaredNode);
end redeclareClass;

function inheritInnerOuter
  "A redeclared class keeps the prefixes inner and outer of the original class.
   MLS 3.7 section 7.3."
  input Class.Prefixes prefs;
  input output InstNode node;
protected
  SCode.Element def = InstNode.definition(node);
  SCode.Prefixes def_prefs;
algorithm
  () := match def
    case SCode.CLASS(prefixes = def_prefs as SCode.PREFIXES())
      guard not AbsynUtil.innerOuterEqual(def_prefs.innerOuter, prefs.innerOuter)
      algorithm
        def_prefs.innerOuter := prefs.innerOuter;
        def.prefixes := def_prefs;
        node := InstNode.setDefinition(def, node);
      then
        ();
    else ();
  end match;
end inheritInnerOuter;

function isSameTypeRedeclare
  "Returns true if both classes are short class definitions of the same type,
   e.g. type T = Real[:] redeclared as type T = Real[3]."
  input SCode.Element originalElement;
  input SCode.Element redeclareElement;
  output Boolean res;
algorithm
  res := match (originalElement, redeclareElement)
    local
      Absyn.TypeSpec ts1, ts2;

    case (SCode.CLASS(classDef = SCode.DERIVED(typeSpec = ts1)),
          SCode.CLASS(classDef = SCode.DERIVED(typeSpec = ts2)))
      then AbsynUtil.pathEqual(AbsynUtil.typeSpecPath(ts1), AbsynUtil.typeSpecPath(ts2));

    else false;
  end match;
end isSameTypeRedeclare;

function redeclareEnum
  input Class redeclareClass;
  input Class originalClass;
  input Class.Prefixes prefixes;
  input Modifier outerMod;
  input InstNode redeclareNode;
  input InstNode originalNode;
  input InstContext.Type context;
  output Class redeclaredClass = redeclareClass;
algorithm
  // Expand the redeclare node so we can check whether it's an enumeration or not.
  expand(redeclareNode, context);
  redeclaredClass := InstNode.getClass(redeclareNode);

  redeclaredClass := match (redeclaredClass, originalClass)
    local
      list<String> lits1, lits2;

    // Redeclare enumeration(:).
    case (_, Class.PARTIAL_BUILTIN(ty = Type.ENUMERATION(literals = {})))
      guard InstNode.isEnumerationType(redeclareNode)
      algorithm
        redeclaredClass := Class.setPrefixes(prefixes, redeclaredClass);
        redeclaredClass := Class.mergeModifier(outerMod, redeclaredClass);
      then
        redeclaredClass;

    // Redeclare normal enumeration.
    case (Class.PARTIAL_BUILTIN(ty = Type.ENUMERATION(literals = lits1)),
          Class.PARTIAL_BUILTIN(ty = Type.ENUMERATION(literals = lits2)))
      algorithm
        if not (listEmpty(lits2) or List.isEqualOnTrue(lits1, lits2, stringEq)) then
          Error.addMultiSourceMessage(Error.REDECLARE_ENUM_NON_SUBTYPE,
            {InstNode.name(originalNode)}, {InstNode.info(redeclareNode), InstNode.info(originalNode)});
          fail();
        end if;

        redeclaredClass.prefixes := prefixes;
        redeclaredClass.modifier := Modifier.merge(outerMod, redeclaredClass.modifier);
      then
        redeclaredClass;

    else
      algorithm
        Error.addMultiSourceMessage(Error.REDECLARE_CLASS_NON_SUBTYPE,
          {Restriction.toString(Class.restriction(originalClass)), InstNode.name(originalNode)},
          {InstNode.info(redeclareNode), InstNode.info(originalNode)});
      then
        fail();

  end match;
end redeclareEnum;

function instLocalComponents
  "Instantiates the local components of a class in the order they are declared.
   See also instDeclaredLater."
  input InstNode node;
  input Attributes attributes;
  input Boolean useBinding;
  input Integer instLevel;
  input InstContext.Type context;
protected
  Class cls = InstNode.getClass(node);
  Option<ComponentInstArgs> args;
algorithm
  args := SOME(ComponentInstArgs.COMPONENT_INST_ARGS(attributes, useBinding, instLevel, context));
  InstNode.updateClass(Class.classTreeApply(cls, function ClassTree.setInstArgs(args = args)), node);

  ClassTree.applyLocalComponents(Class.classTree(cls),
    function instComponent(attributes = attributes, innerMod = Modifier.NOMOD(),
      useBinding = useBinding, instLevel = instLevel, context = context,
      originalAttr = NONE(), propagatedSubs = {}));

  cls := InstNode.getClass(node);
  InstNode.updateClass(Class.classTreeApply(cls, function ClassTree.setInstArgs(args = NONE())), node);
end instLocalComponents;

function instDeclaredLater
  "Instantiates a component that is needed for lookup before its turn, e.g. c in
     package P = Q(n = c.n);
     P.T x;
     constant C c;"
  input InstNode component;
algorithm
  if not Component.isDefinition(InstNode.component(component)) then
    return;
  end if;

  () := match Class.classTree(InstNode.getClass(InstNode.parent(component)))
    local
      ComponentInstArgs args;

    case ClassTree.INSTANTIATED_TREE(instArgs = SOME(args))
      algorithm
        instComponent(component, args.attributes, Modifier.NOMOD(), args.useBinding, args.instLevel, args.context);
      then
        ();

    else ();
  end match;
end instDeclaredLater;

function instComponent
  input InstNode node   "The component node to instantiate";
  input Attributes attributes "Attributes to be propagated to the component.";
  input Modifier innerMod;
  input Boolean useBinding "Ignore the component's binding if false.";
  input Integer instLevel;
  input InstContext.Type context;
  input Option<Attributes> originalAttr = NONE();
  input list<Subscript> propagatedSubs = {};
protected
  Component comp;
  SCode.Element def;
  InstNode comp_node, rdcl_node;
  Modifier outer_mod, inner_mod, cc_mod = innerMod;
  InstNode parent;
  InstContext.Type next_context;
  list<Subscript> propagated_subs;
algorithm
  if InstNode.isEmpty(node) then
    return;
  end if;

  checkOuterComponentMod(node, context);

  if InstNode.isOnlyOuter(node) then
    return;
  end if;

  comp_node := InstNode.resolveOuter(node);
  comp := InstNode.component(comp_node);
  parent := InstNode.parent(comp_node);

  // Skip already instantiated components.
  if not Component.isDefinition(comp) then
    // An already instantiated component might be due to an instantiation loop, check it.
    checkRecursiveDefinition(Component.classInstance(comp), comp_node, limitReached = false);
    return;
  end if;

  Component.COMPONENT_DEF(definition = def, modifier = outer_mod) := comp;

  if Modifier.isRedeclare(outer_mod) then
    Modifier.REDECLARE(element = rdcl_node, innerMod = inner_mod,
      outerMod = outer_mod, constrainingMod = cc_mod, propagatedSubs = propagated_subs) := outer_mod;

    next_context := InstContext.set(context, NFInstContext.REDECLARED);
    instComponentDef(def, inner_mod, Modifier.NOMOD(), NFAttributes.DEFAULT_ATTR,
      useBinding, comp_node, parent, instLevel, originalAttr, {}, next_context);

    // A modifier of the replaceable component is also a modifier of its constraining type.
    cc_mod := Modifier.merge(cc_mod, inner_mod);
    cc_mod := getConstrainingMod(def, parent, cc_mod, instLevel);
    cc_mod := Modifier.merge(cc_mod, innerMod);

    outer_mod := Modifier.merge(InstNode.getModifier(rdcl_node), outer_mod);
    InstNode.setModifier(outer_mod, rdcl_node);
    redeclareComponent(rdcl_node, node, Modifier.NOMOD(), cc_mod, propagated_subs, attributes, node, useBinding, instLevel, context);
  else
    instComponentDef(def, outer_mod, innerMod, attributes, useBinding, comp_node, parent, instLevel, originalAttr, propagatedSubs, context);
  end if;
end instComponent;

function instComponentDef
  input SCode.Element component;
  input Modifier outerMod;
  input Modifier innerMod;
  input Attributes attributes;
  input Boolean useBinding;
  input InstNode node;
  input InstNode parent;
  input Integer instLevel;
  input Option<Attributes> originalAttr = NONE();
  input list<Subscript> propagatedSubs = {};
  input InstContext.Type context;
algorithm
  () := match component
    local
      SourceInfo info;
      Modifier mod;
      list<Dimension> dims;
      Binding binding, condition;
      Attributes attr, ty_attr;
      Component inst_comp;
      InstNode ty_node;
      Class ty;
      SCode.Element elementDefinition;
      Restriction parent_res, res;
      SCode.Comment cmt;

    case SCode.COMPONENT(info = info)
      algorithm
        mod := instElementModifier(component, node, parent, instLevel);

        if not listEmpty(propagatedSubs) then
          mod := Modifier.propagateSubs(mod, propagatedSubs);
        end if;

        mod := Modifier.merge(mod, innerMod);
        mod := Modifier.merge(outerMod, mod);

        dims := list(Dimension.RAW_DIM(d, InstNode.scopeRef(parent)) for d in component.attributes.arrayDims);
        binding := if useBinding then Modifier.binding(mod) else NFBinding.EMPTY_BINDING;

        if not useBinding and Binding.source(Modifier.binding(mod)) == NFBinding.Source.MEMBER and
           not InstContext.inInstanceAPI(context) then
          Error.addSourceMessageAndFail(Error.MODIFIER_OF_MEMBER,
            {InstNode.name(node) + Modifier.toString(mod, printName = false),
             InstNode.name(InstNode.instanceParent(node))}, Modifier.info(mod));
        end if;

        condition := Binding.fromAbsyn(component.condition, false, parent, instLevel, info);

        // Instantiate the component's attributes, and merge them with the
        // attributes of the component's parent (e.g. constant SomeComplexClass c).
        parent_res := Class.restriction(InstNode.getClass(parent));
        attr := Attributes.fromSCode(component.attributes, component.prefixes);
        attr := Attributes.checkDeclaredComponentAttributes(attr, parent_res, node);
        attr := Attributes.mergeComponentAttributes(attributes, attr, node, parent_res);

        if isSome(originalAttr) then
          attr := Attributes.mergeRedeclaredComponentAttributes(Util.getOption(originalAttr), attr, node);
        end if;

        if not attr.isFinal and Modifier.isFinal(mod) then
          attr.isFinal := true;
        end if;

        // Create the untyped component and update the node with it. We need the
        // untyped component in instClass to make sure everything is scoped
        // correctly during lookup, but the class node the component should have
        // is created by instClass. To break the circle we leave the class node
        // empty here, and let instClass set it for us instead.
        inst_comp := Component.COMPONENT(InstNode.EMPTY_NODE(), Type.UNKNOWN(),
          binding, condition, attr, Modifier.overrideComment(mod, SCodeUtil.declarationComment(component.comment, component.prefixes)),
          ComponentState.PartiallyInstantiated, info);
        InstNode.updateComponent(inst_comp, node);

        // Instantiate the type of the component.
        mod := Modifier.propagate(mod, node, node);
        (ty_node, ty_attr) := instTypeSpec(component.typeSpec, mod, attr,
          useBinding and not Binding.isBound(binding), parent, node, info, instLevel, context);

        InstNode.componentApply(node, Component.setType, Type.UNTYPED(ty_node, listArray(dims)));

        if not InstNode.isEmpty(ty_node) then
          ty := InstNode.getClass(ty_node);
          res := Class.restriction(ty);

          /* fix issue https://github.com/OpenModelica/OpenModelica/issues/12533
           * check if restriction is TYPE and has named annotation absoluteValue=false, if so set absoluteValue=false in the component's annotation too.
           * (e.g) type TemperatureDifference = Real (final quantity="ThermodynamicTemperature", final unit="K") annotation(absoluteValue=false);
          */
          elementDefinition := InstNode.definition(ty_node);
          if (Restriction.isType(res) and SCodeUtil.optCommentHasBooleanNamedAnnotationFalse(SCodeUtil.getElementComment(elementDefinition), "absoluteValue")) then
            cmt := Component.comment(InstNode.component(node));
            cmt := SCodeUtil.setAnnotationInComment("absoluteValue", Absyn.Exp.BOOL(false), cmt, replace = false);
            InstNode.componentApply(node, Component.setComment, cmt);
          end if;

          if not InstContext.inRedeclared(context) then
            checkPartialComponent(node, attr, ty_node, Class.isPartial(ty), res, context, info);
          end if;

          checkBindingRestriction(res, binding, node, info);

          // Update some of the attributes now that we now the type of the component.
          ty_attr := Attributes.updateVariability(ty_attr, ty, ty_node, node, context);
          ty_attr := Attributes.updateComponentConnectorType(ty_attr, res, context, node);

          if not referenceEq(attr, ty_attr) then
            InstNode.componentApply(node, Component.setAttributes, ty_attr);
          end if;

          if useBinding and Binding.isUnbound(binding) and not InstContext.inFunction(context) and
             ty_attr.variability <= Variability.PARAMETER and Restriction.isType(res) then
            updateParameterBinding(node, context);
          end if;

        end if;
      then
        ();
  end match;
end instComponentDef;

function instElementModifier
  input SCode.Element element;
  input InstNode component;
  input InstNode parent;
  input Integer instLevel;
  output Modifier mod;
protected
  Modifier cc_mod;
algorithm
  mod := Modifier.fromElement(element, parent, instLevel);

  if InstNode.isRedeclared(component) then
    mod := propagateRedeclaredMod(mod, component);
  else
    cc_mod := instConstrainingMod(element, parent, instLevel);
    mod := Modifier.merge(mod, cc_mod);
  end if;
end instElementModifier;

function instConstrainingMod
  input SCode.Element element;
  input InstNode parent;
  input Integer instLevel;
  output Modifier ccMod;
algorithm
  ccMod := match element
    local
      SCode.Mod smod;

    case SCode.Element.CLASS(prefixes = SCode.Prefixes.PREFIXES(replaceablePrefix =
        SCode.Replaceable.REPLACEABLE(cc = SOME(SCode.ConstrainClass.CONSTRAINCLASS(modifier = smod)))))
      then Modifier.create(smod, element.name, ModifierScope.CLASS(element.name), parent, instLevel);

    case SCode.Element.COMPONENT(prefixes = SCode.Prefixes.PREFIXES(replaceablePrefix =
        SCode.Replaceable.REPLACEABLE(cc = SOME(SCode.ConstrainClass.CONSTRAINCLASS(modifier = smod)))))
      then Modifier.create(smod, element.name, ModifierScope.COMPONENT(element.name), parent, instLevel);

    else Modifier.NOMOD();
  end match;
end instConstrainingMod;

function getConstrainingMod
  input SCode.Element element;
  input InstNode parent;
  input Modifier outerMod;
  input Integer instLevel;
  output Modifier ccMod;
protected
  String name;
  SCode.Mod cc_smod;
algorithm
  cc_smod := SCodeUtil.getConstrainingMod(element);

  if not SCodeUtil.isEmptyMod(cc_smod) then
    name := SCodeUtil.elementName(element);
    ccMod := Modifier.create(cc_smod, name, ModifierScope.fromElement(element), parent, instLevel);
    ccMod := Modifier.merge(outerMod, ccMod);
  else
    ccMod := outerMod;
  end if;
end getConstrainingMod;

function propagateRedeclaredMod
  input Modifier mod;
  input InstNode component;
  output Modifier outMod;
protected
  InstNode parent;
  NFInstNode.ScopeRef rdcl_scope;
algorithm
  outMod := match component
    case InstNode.COMPONENT_NODE(nodeType = InstNodeType.REDECLARED_COMP(parent = rdcl_scope))
      algorithm
        parent := InstNode.getDerivedNode(InstNode.fromCell(rdcl_scope));
        outMod := propagateRedeclaredMod(mod, parent);
      then
        Modifier.propagateBinding(outMod, parent, parent);

    else mod;
  end match;
end propagateRedeclaredMod;

function checkPartialComponent
  input InstNode compNode;
  input Attributes compAttr;
  input InstNode clsNode;
  input Boolean isPartial;
  input Restriction res;
  input InstContext.Type context;
  input SourceInfo info;
algorithm
  if Restriction.isFunction(res) then
    if not isPartial and not InstContext.inRelaxed(context) then
      // The type of a function pointer must be a partial function.
      Error.addSourceMessage(Error.META_FUNCTION_TYPE_NO_PARTIAL_PREFIX,
        {AbsynUtil.pathString(InstNode.scopePath(clsNode))}, info);
      fail();
    end if;
  elseif isPartial and compAttr.innerOuter <> InnerOuter.OUTER then
    if InstContext.inRelaxed(context) and (InstNode.isReplaceable(compNode) or InstNode.isReplaceable(clsNode)) then
      // Used by checkModel.
      System.setHasPartialInstances(true);
    else
      // The type of a component may not be a partial class.
      Error.addMultiSourceMessage(Error.PARTIAL_COMPONENT_TYPE,
        {AbsynUtil.pathString(InstNode.scopePath(compNode)), InstNode.name(clsNode)},
        {InstNode.info(clsNode), info});
      fail();
    end if;
  end if;
end checkPartialComponent;

function checkBindingRestriction
  input Restriction restriction;
  input Binding binding;
  input InstNode component;
  input SourceInfo info;
algorithm
  if Binding.isBound(binding) then
    () := match restriction
      case Restriction.CLOCK() then ();
      case Restriction.CONNECTOR() then ();
      case Restriction.ENUMERATION() then ();
      case Restriction.EXTERNAL_OBJECT() then ();
      case Restriction.FUNCTION() then ();
      case Restriction.RECORD() then ();
      case Restriction.TYPE() then ();
      else
        algorithm
          Error.addSourceMessage(Error.INVALID_SPECIALIZATION_FOR_BINDING_EQUATION,
            {InstNode.name(component), Restriction.toString(restriction)}, info);
        then
          fail();
    end match;
  end if;
end checkBindingRestriction;

function redeclareComponent
  input InstNode redeclareNode;
  input InstNode originalNode;
  input Modifier outerMod;
  input Modifier constrainingMod;
  input list<Subscript> propagatedSubs;
  input Attributes outerAttr;
  input InstNode redeclaredNode;
  input Boolean useBinding;
  input Integer instLevel;
  input InstContext.Type context;
protected
  Component orig_comp, rdcl_comp, new_comp;
  Binding binding, condition;
  Attributes attr;
  Type orig_ty, rdcl_ty;
  SCode.Comment cmt;
  InstNode orig_node, rdcl_node;
  InstNodeType rdcl_type;
algorithm
  // Check that the redeclare element actually is a component.
  if not InstNode.isComponent(redeclareNode) then
    Error.addMultiSourceMessage(Error.INVALID_REDECLARE_AS,
      {InstNode.typeName(originalNode), InstNode.name(originalNode), InstNode.typeName(redeclareNode)},
      {InstNode.info(redeclareNode), InstNode.info(originalNode)});
    fail();
  end if;

  orig_node := InstNode.resolveInner(originalNode);
  orig_comp := InstNode.component(orig_node);

  if not InstContext.inInstanceAPI(context) then
    if Component.isFinal(orig_comp) then
      Error.addMultiSourceMessage(Error.INVALID_REDECLARE, {"final", "component", InstNode.name(orig_node)},
        {InstNode.info(orig_node), InstNode.info(redeclareNode)});
      fail();
    end if;

    if Component.variability(orig_comp) == Variability.CONSTANT then
      Error.addMultiSourceMessage(Error.INVALID_REDECLARE, {"constant", "component", InstNode.name(orig_node)},
        {InstNode.info(orig_node), InstNode.info(redeclareNode)});
      fail();
    end if;
  end if;

  rdcl_type := InstNodeType.REDECLARED_COMP(InstNode.scopeRef(InstNode.parent(orig_node)));
  rdcl_node := InstNode.setNodeType(rdcl_type, redeclareNode);
  rdcl_node := InstNode.copyInstancePtr(orig_node, rdcl_node);
  rdcl_node := InstNode.updateComponent(InstNode.component(redeclareNode), rdcl_node);
  instComponent(rdcl_node, outerAttr, constrainingMod, useBinding, instLevel, context,
    SOME(Component.getAttributes(orig_comp)), propagatedSubs);
  rdcl_comp := InstNode.component(rdcl_node);

  new_comp := match (orig_comp, rdcl_comp)
    case (Component.COMPONENT(ty = orig_ty as Type.UNTYPED()), Component.COMPONENT(ty = rdcl_ty as Type.UNTYPED()))
      algorithm
        if not InstNode.isReplaceable(orig_node) and
           not InstContext.inInstanceAPI(context) and
           not Type.isEqual(Type.arrayElementType(orig_ty), Type.arrayElementType(rdcl_ty)) then
          Error.addMultiSourceMessage(Error.REDECLARE_NON_REPLACEABLE,
              {InstNode.name(orig_node)}, {InstNode.info(orig_node), InstNode.info(rdcl_node)});
          fail();
        end if;

        // Take the binding from the outer modifier, the redeclare, or the
        // original component, in that order of priority.
        binding := Modifier.binding(outerMod);
        if Binding.isUnbound(binding) then
          binding := if Binding.isBound(rdcl_comp.binding) then rdcl_comp.binding else orig_comp.binding;
        end if;

        // A redeclare is not allowed to have a condition expression.
        if Binding.isBound(rdcl_comp.condition) then
          Error.addSourceMessage(Error.REDECLARE_CONDITION,
            {InstNode.name(redeclareNode)}, InstNode.info(redeclareNode));
          fail();
        end if;

        condition := orig_comp.condition;
        attr := rdcl_comp.attributes;

        // Use the dimensions of the redeclare if any, otherwise take them from the original.
        if Type.dimensionCount(rdcl_ty) == 0 then
          rdcl_ty := Type.UNTYPED(rdcl_ty.typeNode, orig_ty.dimensions);
        end if;

        // TODO: Use comment of redeclare if available?
        cmt := orig_comp.comment;
      then
        Component.COMPONENT(rdcl_comp.classInst, rdcl_ty, binding, condition,
          attr, cmt, ComponentState.PartiallyInstantiated, rdcl_comp.info);

    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown components", sourceInfo());
      then
        fail();

  end match;

  InstNode.updateComponent(new_comp, InstNode.resolveInner(redeclaredNode));
end redeclareComponent;

function checkOuterComponentMod
  "Prints an error message and fails if it gets an outer component with a modifier."
  input InstNode node;
  input InstContext.Type context;
protected
  InstNode outer_node;
  SCode.Element elem;
  SCode.Mod smod;
algorithm
  outer_node := InstNode.resolveOuter(node);
  elem := InstNode.definition(outer_node);

  if AbsynUtil.isOnlyOuter(SCodeUtil.prefixesInnerOuter(SCodeUtil.elementPrefixes(elem))) then
    smod := SCodeUtil.componentMod(elem);

    if not SCodeUtil.isEmptyMod(smod) then
      Error.addSourceMessage(Error.OUTER_ELEMENT_MOD,
        {SCodeDump.printModStr(smod), InstNode.name(outer_node)}, InstNode.info(outer_node));

      if not InstContext.inInstanceAPI(context) then
        fail();
      end if;
    end if;
  end if;
end checkOuterComponentMod;

function classConfidence
  "Returns the confidence of the start attributes a component gets from its
   type (MLS 8.6.2 with the type rule from ModelicaSpecification#3933): the
   instance level of the innermost redeclare the type is looked up through, or
   the component's own level if the type is not redeclared."
  input InstNode clsNode;
  input InstNode scope "The scope the type was looked up from.";
  input Integer instLevel;
  input list<InstNode> prefixes = {} "The classes the type was looked up through.";
  output Integer confidence = instLevel;
protected
  InstNode node = scope;
  list<InstNode> enclosing = {};
  InstNodeType ty;
algorithm
  // Only a redeclared class lowers the confidence.
  if not (hasRedeclaredScope(clsNode) or List.any(prefixes, isRedeclaredClass)) then
    return;
  end if;

  // Redeclares of the scopes enclosing the component did not determine its type.
  while not (InstNode.isEmpty(node) or InstNode.isTopScope(node)) loop
    enclosing := node :: enclosing;
    node := instanceScope(node);
  end while;

  node := clsNode;
  while not (InstNode.isEmpty(node) or InstNode.isTopScope(node) or
             List.exist1(enclosing, InstNode.refEqual, node)) loop
    () := match node
      case InstNode.CLASS_NODE(nodeType = ty as InstNodeType.REDECLARED_CLASS())
        algorithm
          confidence := min(confidence, ty.confidence);
        then
          ();

      else ();
    end match;

    node := instanceScope(node);
  end while;

  // A package alias that shares the instance of the package it names is not in
  // the instance scope chain of what is looked up through it, so the redeclares
  // on the lookup path have to be considered too.
  for p in prefixes loop
    if not List.exist1(enclosing, InstNode.refEqual, p) then
      () := match p
        case InstNode.CLASS_NODE(nodeType = ty as InstNodeType.REDECLARED_CLASS())
          algorithm
            confidence := min(confidence, ty.confidence);
          then
            ();

        else ();
      end match;
    end if;
  end for;
end classConfidence;

function isRedeclaredClass
  input InstNode node;
  output Boolean res;
algorithm
  res := match node
    case InstNode.CLASS_NODE(nodeType = InstNodeType.REDECLARED_CLASS()) then true;
    else false;
  end match;
end isRedeclaredClass;

function hasRedeclaredScope
  "Whether a redeclared class is on the instance scope chain of a node."
  input InstNode node;
  output Boolean res = false;
protected
  InstNode scope = node;
algorithm
  while not (InstNode.isEmpty(scope) or InstNode.isTopScope(scope)) loop
    if isRedeclaredClass(scope) then
      res := true;
      return;
    end if;

    scope := instanceScope(scope);
  end while;
end hasRedeclaredScope;

function instanceScope
  "Returns the scope a node was instantiated in, for a redeclared class the
   scope of the class it replaced. The scope is borrowed: it is only for
   inspecting and comparing."
  input InstNode node;
  output InstNode scope;
algorithm
  scope := match node
    local NFInstNode.ScopeRef ext_scope;
    case InstNode.CLASS_NODE(nodeType = InstNodeType.BASE_CLASS(parent = ext_scope))
      then InstNode.borrow(ext_scope);
    case InstNode.CLASS_NODE(nodeType = InstNodeType.REDECLARED_CLASS(parent = ext_scope))
      then InstNode.borrow(ext_scope);
    else InstNode.borrowParent(node);
  end match;
end instanceScope;

function markTypeModifier
  "Marks the modifiers a type applies to its attributes as coming from the type,
   with the type's confidence. Modifiers on other classes modify components and
   are left alone."
  input output Modifier mod;
  input Restriction res;
  input Integer confidence;
algorithm
  mod := match res
    case Restriction.TYPE() then Modifier.setSource(mod, NFBinding.Source.TYPE, confidence);
    case Restriction.ENUMERATION() then Modifier.setSource(mod, NFBinding.Source.TYPE, confidence);
    else mod;
  end match;
end markTypeModifier;

function instTypeSpec
  input Absyn.TypeSpec typeSpec;
  input Modifier modifier;
  input Attributes attributes;
  input Boolean useBinding;
  input InstNode scope;
  input InstNode parent;
  input SourceInfo info;
  input Integer instLevel;
  input InstContext.Type context;
  output InstNode node;
  output Attributes outAttributes;
protected
  list<InstNode> prefixes;
  Absyn.Path path;
algorithm
  try
    (node, prefixes) := Lookup.lookupClassName(AbsynUtil.typeSpecPath(typeSpec), scope, context, info);

    // An instantiated class is reused, so the depth limit cannot catch a
    // loop through it. Other classes may occur again if the tree is finite.
    if instLevel >= 100 or isInstantiatedClass(node) then
      checkRecursiveDefinition(node, parent, limitReached = instLevel >= 100);
    end if;

    node := expand(node, context);
    (node, outAttributes) := instClass(node, modifier, attributes, useBinding, instLevel,
      classConfidence(node, scope, instLevel, prefixes), parent, context);
  else
    true := InstContext.inInstanceAPI(context);
    outAttributes := attributes;
    node := InstNode.EMPTY_NODE();
  end try;
end instTypeSpec;

function checkRecursiveDefinition
  "Prints an error if a component causes a loop in the instance tree, for
   example because it has the same type as one of its parents. If the depth
   limit of the instance tree is reached, indicated by limitReached = true, then
   some error is always given. Otherwise an error is only given if an actual
   issue can be detected."
  input InstNode componentType;
  input InstNode component;
  input Boolean limitReached;
protected
  InstNode parent = InstNode.parent(component);
  InstNode parent_type;
algorithm
  // Functions can contain instances of a parent, e.g. in equalityConstraint
  // functions, so skip this check for functions.
  if not Class.isFunction(InstNode.getClass(parent)) then
    // Check whether any parent of the component has the same type as the component.
    while not InstNode.isEmpty(parent) loop
      parent_type := InstNode.classScope(parent);

      // Check equality by comparing the definitions, because comparing the
      // nodes or instances in the nodes is unreliable due to instantiation
      // creating new nodes.
      if referenceEq(InstNode.definition(componentType), InstNode.definition(parent_type)) then
        Error.addSourceMessage(Error.RECURSIVE_DEFINITION,
          {InstNode.name(component), InstNode.name(InstNode.classScope(InstNode.parent(component)))},
          InstNode.info(component));
        // Remove the class node from the component to avoid infinite loops when
        // using the instance API.
        InstNode.componentApply(component, Component.setClassInstance, InstNode.EMPTY_NODE());
        fail();
      end if;

      // The enclosing scopes of the root class are not part of the instance tree.
      if InstNode.isRootClass(parent) then
        break;
      end if;

      parent := InstNode.parent(parent);
    end while;
  end if;

  if limitReached then
    // If we couldn't determine the exact cause of the recursion, print a generic error.
    Error.addSourceMessage(Error.INST_RECURSION_LIMIT_REACHED,
      {AbsynUtil.pathString(InstNode.scopePath(component))}, InstNode.info(component));
    InstNode.componentApply(component, Component.setClassInstance, InstNode.EMPTY_NODE());
    fail();
  end if;
end checkRecursiveDefinition;

function isInstantiatedClass
  input InstNode node;
  output Boolean res;
algorithm
  res := match InstNode.getClass(node)
    case Class.EXPANDED_CLASS(elements = ClassTree.INSTANTIATED_TREE()) then true;
    else false;
  end match;
end isInstantiatedClass;

function updateParameterBinding
  "Tries to update the binding of a fixed parameter without binding by using the
   parameter's start attribute."
  input InstNode node;
  input InstContext.Type context;
protected
  Component comp;
  Binding binding;
algorithm
  if InstContext.inRedeclared(context) then
    // Don't update the binding if the parameter is being redeclared.
    return;
  end if;

  comp := InstNode.component(node);

  if not Component.isFixed(comp) or InstNode.hasBinding(node) then
    // If the parameter is not fixed or belongs to a record with a binding, do nothing.
    return;
  end if;

  binding := Component.getTypeAttributeBinding(comp, "start");

  if Binding.isBound(binding) and not Binding.hasTypeOrigin(binding) then
    if not InstContext.inRelaxed(context) then
      if isNone(Component.getDialogEnable(comp)) then
        Error.addSourceMessage(Error.UNBOUND_PARAMETER_WITH_START_VALUE_WARNING,
          {AbsynUtil.pathString(InstNode.scopePath((node))), Binding.toString(binding)}, InstNode.info(node));
      else
        // The annotation can only be evaluated later, see Typing.checkStartBinding.
        binding := Binding.setSource(NFBinding.Source.START, binding);
      end if;
    end if;

    binding := Binding.unpropagate(binding, node);

    if Binding.isEach(binding) then
      binding := Binding.expandEach(binding, node);
    end if;

    comp := Component.setBinding(binding, comp);
    InstNode.updateComponent(comp, node);
  end if;
end updateParameterBinding;

function instDimension
  input Dimension dimension;
  input InstContext.Type context;
  input InstSettings settings;
  input SourceInfo info;
  output Dimension outDimension;
protected
  Absyn.Subscript dim;
  Expression exp;
algorithm
  outDimension := match dimension
    case Dimension.RAW_DIM(dim = dim)
      then
        match dim
          case Absyn.NOSUB() then Dimension.UNKNOWN();
          case Absyn.SUBSCRIPT()
            algorithm
              try
                exp := instExp(dim.subscript, InstNode.fromCell(dimension.scope), context, info);
              else
                true := InstContext.inRelaxed(context);
                outDimension := Dimension.UNKNOWN();
                return;
              end try;

              if settings.resizableArrays then
                exp := Expression.map(exp, function instResizable(context = context));
              end if;
            then
              Dimension.UNTYPED(exp, false);
        end match;

    else dimension;
  end match;
end instDimension;

function instResizable
  "only updates component pointers. Constants and evaluated parameters of the
  model are resizable with a fixed size, see BackendExtension.Annotations.create."
  input output Expression exp;
  input InstContext.Type context;
algorithm
  () := match exp
    local
      InstNode node;
      Component comp;
      Attributes attr;

    case Expression.CREF(cref = ComponentRef.CREF())
      guard InstNode.isComponent(ComponentRef.node(exp.cref)) and
            isResizableSize(exp.cref, InstNode.component(ComponentRef.node(exp.cref)), context)
      algorithm
        node := ComponentRef.node(exp.cref);
        comp := InstNode.component(node);
        () :=match comp
          case Component.COMPONENT(attributes = attr) algorithm
            attr.variability := Variability.NON_STRUCTURAL_PARAMETER;
            attr.isResizable := true;
            comp.attributes := attr;
            InstNode.updateComponent(comp, node);
          then ();
          else ();
        end match;
    then ();
    else ();
  end match;
end instResizable;

function isResizableSize
  input ComponentRef cref;
  input Component comp;
  input InstContext.Type context;
  output Boolean b;
protected
  Variability var = Component.variability(comp);
algorithm
  if var == Variability.PARAMETER then
    b := not (Util.getOptionOrDefault(Component.getEvaluateAnnotation(comp), false) and InstContext.inFunction(context));
  else
    // constants of other classes can also be looked up through the class
    // (e.g. Medium.nX), which requires them to stay constant
    b := var == Variability.CONSTANT and not InstContext.inFunction(context)
         and InstNode.isRootElement(ComponentRef.node(cref))
         and not ComponentRef.isPackageConstant(cref);
  end if;
end isResizableSize;

function instExpressions
  input InstNode node;
  input InstNode scope = node;
  input output Sections sections = Sections.EMPTY();
  input ConnectBreakTree.Tree connectBreaks = ConnectBreakTree.new();
  input InstContext.Type context;
  input InstSettings settings;
protected
  Class cls = InstNode.getClass(node), inst_cls;
  array<InstNode> local_comps, exts;
  ClassTree cls_tree;
  array<Dimension> dims;
  SourceInfo info;
  Type ty;
  InstContext.Type next_context;
  ConnectBreakTree.Tree connect_breaks;
  list<Mutable<ConnectBreakTree.Entry>> local_connect_breaks;
algorithm
  () := match cls
    // Long class declaration of a type.
    case Class.EXPANDED_CLASS(elements = cls_tree, restriction = Restriction.TYPE())
      algorithm
        // Instantiate expressions in the extends nodes.
        exts := ClassTree.getExtends(cls_tree);
        for ext in exts loop
          instExpressions(ext, ext, sections, connectBreaks, context, settings);
        end for;

        // A type must extend a basic type.
        if arrayLength(exts) == 1 then
          ty := Type.COMPLEX(InstNode.identityCell(node), ComplexType.EXTENDS_TYPE(InstNode.identityCell(exts[1])));
        elseif SCodeUtil.hasBooleanNamedAnnotationInClass(InstNode.definition(node), "__OpenModelica_builtinType") then
          ty := Type.COMPLEX(InstNode.identityCell(node), ComplexType.CLASS());
        else
          Error.addSourceMessage(Error.MISSING_TYPE_BASETYPE,
            {InstNode.name(node)}, InstNode.info(node));
          fail();
        end if;

        cls_tree := ClassTree.flatten(cls_tree);
        inst_cls := Class.INSTANCED_CLASS(ty, cls_tree, Sections.EMPTY(), cls.prefixes, cls.restriction);
        InstNode.updateClass(inst_cls, node);
      then
        ();

    case Class.EXPANDED_CLASS(elements = cls_tree)
      algorithm
        (connect_breaks, local_connect_breaks) := ConnectBreakTree.appendBreaksInNode(node, connectBreaks);

        // Instantiate expressions in the extends nodes.
        if settings.mergeExtendsSections then
          for ext in ClassTree.getExtends(cls_tree) loop
            sections := instExpressions(ext, ext, sections, connect_breaks, context, settings);
          end for;
        else
          for ext in ClassTree.getExtends(cls_tree) loop
            instExpressions(ext, ext, sections, connect_breaks, context, settings);
          end for;
        end if;

        // Instantiate expressions in the local components.
        ClassTree.applyLocalComponents(cls_tree,
          function instComponentExpressions(context = context, settings = settings));

        // Flatten the class tree so we don't need to deal with extends anymore.
        cls.elements := ClassTree.flatten(cls_tree);
        InstNode.updateClass(cls, node);

        // Instantiate local equation/algorithm sections.
        next_context := if Restriction.isFunction(cls.restriction) then
          NFInstContext.FUNCTION else NFInstContext.CLASS;
        next_context := InstContext.set(context, next_context);
        sections := instSections(node, scope, connect_breaks, next_context, sections);
        ConnectBreakTree.checkUnmatchedBreaks(local_connect_breaks);

        ty := makeComplexType(cls.restriction, node, cls);
        inst_cls := Class.INSTANCED_CLASS(ty, cls.elements, sections, cls.prefixes, cls.restriction);
        InstNode.updateClass(inst_cls, node);

        instComplexType(ty, context);
      then
        ();

    case Class.EXPANDED_DERIVED(dims = dims)
      algorithm
        sections := instExpressions(cls.baseClass, scope, sections, connectBreaks, context, settings);

        info := InstNode.info(node);

        for i in 1:arrayLength(dims) loop
          dims[i] := instDimension(dims[i], context, settings, info);
        end for;

        if Restriction.isRecord(cls.restriction) then
          instRecordConstructor(node, context);
        end if;
      then
        ();

    case Class.INSTANCED_BUILTIN(elements = ClassTree.FLAT_TREE(components = local_comps))
      algorithm
        for comp in local_comps loop
          instComponentExpressions(comp, context, settings);
        end for;
      then
        ();

    case Class.INSTANCED_BUILTIN() then ();
    case Class.INSTANCED_CLASS() then ();

    else
      algorithm
        Error.terminate(getInstanceName() + " got invalid class", sourceInfo());
      then
        fail();

  end match;
end instExpressions;

function makeComplexType
  input Restriction restriction;
  input InstNode node;
  input Class cls;
  output Type ty;
protected
  ComplexType cty;
algorithm
  cty := match restriction
    case Restriction.RECORD()
      then makeRecordComplexType(InstNode.classScope(InstNode.getDerivedNode(node)), cls);
    else ComplexType.CLASS();
  end match;

  ty := Type.COMPLEX(InstNode.identityCell(node), cty);
end makeComplexType;

function makeRecordComplexType
  input InstNode node;
  input Class cls;
  output ComplexType ty;
protected
  InstNode cls_node;
  UnorderedMap<String, Integer> indexMap = UnorderedMap.new<Integer>(stringHashDjb2, stringEq);
algorithm
  cls_node := if SCodeUtil.isOperatorRecord(InstNode.definition(node))
    then InstNode.classScope(node) else InstNode.classScope(InstNode.getDerivedNode(node));
  ty := ComplexType.RECORD(InstNode.identityCell(cls_node), listArray({}), indexMap);
end makeRecordComplexType;

function instComplexType
  input Type ty;
  input InstContext.Type context;
algorithm
  () := match ty
    local
      InstNode node;
      NFInstNode.ScopeRef cell;

    case Type.COMPLEX(complexTy = ComplexType.RECORD(cell))
      // Make sure it's really a record, and not e.g. a record inherited by a model.
      // TODO: This check should really be InstNode.isRecord(node), but that
      //       causes issues with e.g. ComplexInput/ComplexOutput.
      guard not InstNode.isModel(InstNode.borrow(cell))
      algorithm
        instRecordConstructor(InstNode.borrow(cell), context);
      then
        ();

    else ();
  end match;
end instComplexType;

function instRecordConstructor
  input InstNode node;
  input InstContext.Type context;
protected
  CachedData cache;
algorithm
  cache := InstNode.getFuncCache(node);

  () := match cache
    case CachedData.FUNCTION() then ();
    else
      algorithm
        InstNode.cacheInitFunc(node);

        if SCodeUtil.isOperatorRecord(InstNode.definition(node)) then
          OperatorOverloading.instConstructor(InstNode.fullPath(node), node, context, InstNode.info(node));
        else
          Record.instDefaultConstructor(InstNode.fullPath(node), node, context, InstNode.info(node));
        end if;
      then
        ();

  end match;
end instRecordConstructor;

function instBuiltinAttribute
  input output Modifier attribute;
  input InstNode node;
  input InstContext.Type context;
algorithm
  () := match attribute
    local
      Binding binding;

    case Modifier.MODIFIER(binding = binding)
      algorithm
        attribute.binding := instBinding(binding, context);
      then
        ();

    // Redeclaration of builtin attributes is not allowed.
    case Modifier.REDECLARE()
      algorithm
        Error.addSourceMessage(Error.INVALID_REDECLARE_IN_BASIC_TYPE,
          {Modifier.name(attribute)}, Modifier.info(attribute));
      then
        fail();

    else ();
  end match;
end instBuiltinAttribute;

function instComponentExpressions
  input InstNode component;
  input InstContext.Type context;
  input InstSettings settings;
protected
  InstNode node;
  Component c;
  array<Dimension> dims;
algorithm
  if InstNode.isEmpty(component) or InstNode.isOnlyOuter(component) then
    return;
  end if;

  node := InstNode.resolveOuter(component);
  c := InstNode.component(node);

  () := match c
    case Component.COMPONENT(ty = Type.UNTYPED(dimensions = dims))
      guard c.state == ComponentState.PartiallyInstantiated
      algorithm
        // This is to avoid instantiating the same component multiple times,
        // which can otherwise happen with duplicate components at this stage.
        c.state := ComponentState.FullyInstantiated;
        InstNode.updateComponent(c, node);

        if not InstNode.isEmpty(c.classInst) then
          c.binding := convertUnitfulLiterals(node, c);
        end if;

        c.binding := instBinding(c.binding, context);
        c.condition := instBinding(c.condition, context);

        if not InstNode.isEmpty(c.classInst) then
          instExpressions(c.classInst, node, context = context, settings = settings);
        end if;

        for i in 1:arrayLength(dims) loop
          dims[i] := instDimension(dims[i], context, settings, c.info);
        end for;

        InstNode.updateComponent(c, node);
      then
        ();

    case Component.COMPONENT() then ();
    case Component.ENUM_LITERAL() then ();
    case Component.TYPE_ATTRIBUTE(modifier = Modifier.NOMOD()) then ();

    case Component.TYPE_ATTRIBUTE()
      algorithm
        c.modifier := instBuiltinAttribute(c.modifier, component, context);
        InstNode.updateComponent(c, node);
      then
        ();

    else
      algorithm
        if not InstContext.inRelaxed(context) then
          Error.terminate(getInstanceName() + " got invalid component", sourceInfo());
          fail();
        end if;
      then
        ();

  end match;
end instComponentExpressions;

function convertUnitfulLiterals
  "Converts a (negated) unitful literal that is the whole binding equation or
   start/min/max/nominal modifier of a component to the component's unit.
   Returns the component's binding and updates the modifiers in place."
  input InstNode node;
  input Component component;
  output Binding binding = Component.getBinding(component);
protected
  Option<Class> ocls;
  Class cls;
  Boolean convert_binding;
  list<InstNode> attrs = {};
  InstNode attr_node;
  Component attr;
  String unit, name;
  Option<Boolean> abs_value;
algorithm
  ocls := realTypeClass(Component.classInstance(component));

  if isNone(ocls) then
    return;
  end if;

  SOME(cls) := ocls;

  convert_binding := isUnitfulBinding(binding);

  for attr_name in {"start", "min", "max", "nominal"} loop
    attr_node := ClassTree.lookupElement(attr_name, Class.classTree(cls));

    if isUnitfulBinding(Component.getBinding(InstNode.component(attr_node))) then
      attrs := attr_node :: attrs;
    end if;
  end for;

  if not convert_binding and listEmpty(attrs) then
    return;
  end if;

  unit := match Class.lookupAttributeBinding("unit", cls)
    case Binding.RAW_BINDING(bindingExp = Absyn.Exp.STRING(value = unit))
      then System.unescapedString(unit);
    case Binding.UNTYPED_BINDING(bindingExp = Expression.STRING(value = unit)) then unit;
    case Binding.TYPED_BINDING(bindingExp = Expression.STRING(value = unit)) then unit;
    else "";
  end match;

  if stringEmpty(unit) then
    return;
  end if;

  name := InstNode.name(node);
  abs_value := SCodeUtil.lookupBooleanAnnotationMod(
    SCodeUtil.lookupElementAnnotation(InstNode.definition(node), "absoluteValue"));

  if isNone(abs_value) then
    abs_value := typeAbsoluteValue(Component.classInstance(component));
  end if;

  if convert_binding then
    binding := convertUnitfulBinding(binding, unit, abs_value, name);
  end if;

  for attr_node in attrs loop
    attr := InstNode.component(attr_node);
    attr := Component.setBinding(
      convertUnitfulBinding(Component.getBinding(attr), unit, abs_value, name), attr);
    InstNode.updateComponent(attr, attr_node);
  end for;
end convertUnitfulLiterals;

function realTypeClass
  "Returns the builtin Real class a type is derived from, the only type with a unit."
  input InstNode node;
  output Option<Class> outCls;
protected
  Class cls = InstNode.getClass(node);
algorithm
  outCls := match cls
    case Class.EXPANDED_DERIVED() then realTypeClass(cls.baseClass);
    case Class.INSTANCED_BUILTIN(ty = Type.REAL()) then SOME(cls);
    else NONE();
  end match;
end realTypeClass;

function typeAbsoluteValue
  "Returns the absoluteValue annotation of a type, which is inherited by the
   types derived from it."
  input InstNode node;
  output Option<Boolean> absValue;
protected
  Class cls;
algorithm
  absValue := SCodeUtil.lookupBooleanAnnotationMod(
    SCodeUtil.lookupElementAnnotation(InstNode.definition(node), "absoluteValue"));

  if isNone(absValue) then
    cls := InstNode.getClass(node);

    absValue := match cls
      case Class.EXPANDED_DERIVED() then typeAbsoluteValue(cls.baseClass);
      else NONE();
    end match;
  end if;
end typeAbsoluteValue;

function isUnitfulBinding
  input Binding binding;
  output Boolean res;
algorithm
  res := match binding
    case Binding.RAW_BINDING(bindingExp = Absyn.Exp.UNITFUL_LITERAL()) then true;
    case Binding.RAW_BINDING(bindingExp = Absyn.Exp.UNARY(op = Absyn.Operator.UMINUS(),
                                                          exp = Absyn.Exp.UNITFUL_LITERAL())) then true;
    else false;
  end match;
end isUnitfulBinding;

function convertUnitfulBinding
  input output Binding binding;
  input String unit;
  input Option<Boolean> absValue;
  input String name;
algorithm
  () := match binding
    case Binding.RAW_BINDING()
      algorithm
        binding.bindingExp := convertUnitfulLiteral(binding.bindingExp, unit, absValue, name, binding.info);
      then
        ();

    else ();
  end match;
end convertUnitfulBinding;

function convertUnitfulLiteral
  "Converts e.g. -5'cm' to -0.05 for unit m. A literal that can't be converted
   is returned as the bare number after a warning."
  input Absyn.Exp exp;
  input String unit;
  input Option<Boolean> absValue;
  input String name;
  input SourceInfo info;
  output Absyn.Exp outExp;
protected
  Absyn.Exp value_exp;
  String lit_unit;
  Boolean negated;
  Real value, from_factor, from_offset, to_factor, to_offset;
  Unit.StringToUnitTable known_units;
  Unit.Unit from, to;
algorithm
  (value_exp, lit_unit, negated) := match exp
    case Absyn.Exp.UNITFUL_LITERAL(value = value_exp, unit = lit_unit) then (value_exp, lit_unit, false);
    case Absyn.Exp.UNARY(exp = Absyn.Exp.UNITFUL_LITERAL(value = value_exp, unit = lit_unit))
      then (value_exp, lit_unit, true);
  end match;

  outExp := if negated then Absyn.Exp.UNARY(Absyn.Operator.UMINUS(), value_exp) else value_exp;

  if lit_unit == unit then
    return;
  end if;

  known_units := Unit.getKnownUnits();
  ErrorExt.setCheckpoint(getInstanceName());
  try
    from := Unit.parseUnitString(lit_unit, known_units);
    to := Unit.parseUnitString(unit, known_units);
    (from_factor, from_offset, to_factor, to_offset) := unitConversion(from, to);
  else
    ErrorExt.rollBack(getInstanceName());
    Error.addSourceMessage(Error.UNITFUL_LITERAL_UNIT_CONFLICT, {Dump.printExpStr(exp), unit, name}, info);
    return;
  end try;
  ErrorExt.rollBack(getInstanceName());

  value := match value_exp
    case Absyn.Exp.INTEGER() then intReal(value_exp.value);
    case Absyn.Exp.REAL() then stringReal(value_exp.value);
  end match;

  if negated then
    value := -value;
  end if;

  if from_offset <> to_offset then
    if isNone(absValue) then
      Error.addSourceMessage(Error.UNITFUL_LITERAL_ABSOLUTE_VALUE, {Dump.printExpStr(exp), unit, name}, info);
      return;
    elseif Util.getOption(absValue) then
      value := (value * from_factor + from_offset - to_offset) / to_factor;
    else
      value := scaleUnitValue(value, from_factor, to_factor);
    end if;
  else
    value := scaleUnitValue(value, from_factor, to_factor);
  end if;

  // 15 digits drop the noise of the conversion, e.g. -20'degC' = 253.14999999999998'K'.
  outExp := Absyn.Exp.REAL(System.sprintff("%.15g", abs(value)));

  if value < 0 then
    outExp := Absyn.Exp.UNARY(Absyn.Operator.UMINUS(), outExp);
  end if;
end convertUnitfulLiteral;

function unitConversion
  "Returns the factors and offsets of two units, failing if their dimensions differ."
  input Unit.Unit from;
  input Unit.Unit to;
  output Real fromFactor;
  output Real fromOffset;
  output Real toFactor;
  output Real toOffset;
algorithm
  (fromFactor, fromOffset, toFactor, toOffset) := match (from, to)
    case (Unit.UNIT(), Unit.UNIT())
      guard from.s == to.s and from.m == to.m and from.g == to.g and from.A == to.A and
            from.K == to.K and from.mol == to.mol and from.cd == to.cd
      then (from.factor, from.offset, to.factor, to.offset);
  end match;
end unitConversion;

function scaleUnitValue
  "Divides by the larger factor ratio to avoid e.g. 3 * 0.01 = 0.030000000000000002."
  input Real value;
  input Real fromFactor;
  input Real toFactor;
  output Real outValue = if fromFactor >= toFactor then value * (fromFactor / toFactor)
                                                   else value / (toFactor / fromFactor);
end scaleUnitValue;

function instBinding
  input output Binding binding;
  input InstContext.Type context;
algorithm
  if InstContext.inInstanceAPI(context) then
    ErrorExt.setCheckpoint(getInstanceName());
    try
      binding := instBinding(binding, InstContext.unset(context, NFInstContext.INSTANCE_API));
    else
      binding := Binding.INVALID_BINDING(binding, ErrorExt.getCheckpointMessages());
    end try;
    ErrorExt.delCheckpoint(getInstanceName());
  else
    binding := match binding
      local
        Expression bind_exp;

      // Binding is removed by a break, change it to an unbound binding.
      case Binding.RAW_BINDING(bindingExp = Absyn.Exp.BREAK()) then Binding.UNBOUND();

      case Binding.RAW_BINDING()
        algorithm
          bind_exp := instExp(binding.bindingExp, InstNode.fromCell(binding.scope), context, binding.info);

          if not listEmpty(binding.subs) then
            bind_exp := Expression.SUBSCRIPTED_EXP(bind_exp, binding.subs, Type.UNKNOWN(), true);
          end if;
        then
          Binding.UNTYPED_BINDING(bind_exp, false, binding.scope, binding.eachType, binding.source, binding.confidence, binding.info);

      else binding;
    end match;
  end if;
end instBinding;

function instExpOpt
  input Option<Absyn.Exp> absynExp;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Option<Expression> exp;
algorithm
  exp := match absynExp
    local
      Absyn.Exp aexp;

    case NONE() then NONE();
    case SOME(aexp) then SOME(instExp(aexp, scope, context, info));

  end match;
end instExpOpt;

function instExp
  input Absyn.Exp absynExp;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Expression exp;
algorithm
  exp := match absynExp
    local
      Expression e1, e2, e3;
      Option<Expression> oe;
      Operator op;
      list<Expression> expl;
      list<list<Expression>> expll;
      Absyn.Exp absynExp1;
      array<Expression> arr;
      String name;

    case Absyn.Exp.INTEGER() then Expression.INTEGER(absynExp.value);
    case Absyn.Exp.REAL() then Expression.REAL(stringReal(absynExp.value));
    case Absyn.Exp.STRING() then Expression.STRING(System.unescapedString(absynExp.value));
    case Absyn.Exp.BOOL() then Expression.BOOLEAN(absynExp.value);

    case Absyn.Exp.CREF() guard InstContext.inScripting(context)
      then instScriptCref(absynExp.componentRef, scope, context, info);

    case Absyn.Exp.CREF()
      then instCref(absynExp.componentRef, scope, context, info);

    case Absyn.Exp.ARRAY()
      algorithm
        arr := Array.mapList(absynExp.arrayExp,
          function instExp(scope = scope, context = context, info = info));
      then
        Expression.makeArrayCheckLiteral(Type.UNKNOWN(), arr);

    case Absyn.Exp.MATRIX()
      algorithm
        expll := list(list(instExp(e, scope, context, info) for e in el) for el in absynExp.matrix);
      then
        Expression.MATRIX(expll);

    case Absyn.Exp.RANGE()
      algorithm
        e1 := instExp(absynExp.start, scope, context, info);
        oe := instExpOpt(absynExp.step, scope, context, info);
        e3 := instExp(absynExp.stop, scope, context, info);
      then
        Expression.RANGE(Type.UNKNOWN(), e1, oe, e3);

    case Absyn.Exp.TUPLE(expressions={absynExp1}) then instExp(absynExp1, scope, context, info);

    case Absyn.Exp.TUPLE()
      algorithm
        expl := list(instExp(e, scope, context, info) for e in absynExp.expressions);
      then
        Expression.TUPLE(Type.UNKNOWN(), expl);

    case Absyn.Exp.BINARY()
      algorithm
        e1 := instExp(absynExp.exp1, scope, context, info);
        e2 := instExp(absynExp.exp2, scope, context, info);
        op := Operator.fromAbsyn(absynExp.op);
      then
        Expression.BINARY(e1, op, e2);

    case Absyn.Exp.UNARY()
      algorithm
        e1 := instExp(absynExp.exp, scope, context, info);
        op := Operator.fromAbsyn(absynExp.op);
      then
        Expression.makeUnary(op, e1);

    case Absyn.Exp.LBINARY()
      algorithm
        e1 := instExp(absynExp.exp1, scope, context, info);
        e2 := instExp(absynExp.exp2, scope, context, info);
        op := Operator.fromAbsyn(absynExp.op);
      then
        Expression.LBINARY(e1, op, e2);

    case Absyn.Exp.LUNARY()
      algorithm
        e1 := instExp(absynExp.exp, scope, context, info);
        op := Operator.fromAbsyn(absynExp.op);
      then
        Expression.LUNARY(op, e1);

    case Absyn.Exp.RELATION()
      algorithm
        e1 := instExp(absynExp.exp1, scope, context, info);
        e2 := instExp(absynExp.exp2, scope, context, info);
        op := Operator.fromAbsyn(absynExp.op);
      then
        Expression.RELATION(e1, op, e2, -1);

    case Absyn.Exp.IFEXP()
      algorithm
        e3 := instExp(absynExp.elseBranch, scope, context, info);

        for branch in listReverse(absynExp.elseIfBranch) loop
          e1 := instExp(Util.tuple21(branch), scope, context, info);
          e2 := instExp(Util.tuple22(branch), scope, context, info);
          e3 := Expression.IF(Type.UNKNOWN(), e1, e2, e3);
        end for;

        e1 := instExp(absynExp.ifExp, scope, context, info);
        e2 := instExp(absynExp.trueBranch, scope, context, info);
      then
        Expression.IF(Type.UNKNOWN(), e1, e2, e3);

    case Absyn.Exp.CALL()
      then Call.instantiate(absynExp.function_, absynExp.functionArgs, scope, context, info);

    case Absyn.Exp.PARTEVALFUNCTION()
      then instPartEvalFunction(absynExp.function_, absynExp.functionArgs, scope, context, info);

    case Absyn.Exp.END() then Expression.END();
    case Absyn.Exp.EXPRESSIONCOMMENT() then instExp(absynExp.exp, scope, context, info);

    case Absyn.Exp.SUBSCRIPTED_EXP()
      then Expression.SUBSCRIPTED_EXP(
        instExp(absynExp.exp, scope, context, info),
        list(instSubscript(Subscript.RAW_SUBSCRIPT(s), scope, context, info) for s in absynExp.subscripts),
        Type.UNKNOWN(),
        false
      );

    case Absyn.Exp.DOT(index = Absyn.Exp.CREF(Absyn.ComponentRef.CREF_IDENT(name = name, subscripts = {})))
      then Expression.RECORD_ELEMENT(instExp(absynExp.exp, scope, context, info), 0, name, Type.UNKNOWN());

    case Absyn.Exp.UNITFUL_LITERAL() then instExp(absynExp.value, scope, context, info);

    // Quoted by TypeCheck.matchTypes once the expected $Code type is known.
    case Absyn.Exp.CODE() guard InstContext.inScripting(context)
      then Expression.CODE(absynExp.code, Type.UNKNOWN());

    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown expression: " + Dump.printExpStr(absynExp), sourceInfo());
      then
        fail();

  end match;
end instExp;

function instCref
  input Absyn.ComponentRef absynCref;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Expression crefExp;
protected
  ComponentRef cref;
  InstNode found_scope;
algorithm
  (cref, found_scope) := match absynCref
    case Absyn.ComponentRef.WILD() then (ComponentRef.WILD(), scope);
    case Absyn.ComponentRef.ALLWILD() then (ComponentRef.WILD(), scope);
    else Lookup.lookupComponent(absynCref, scope, context, info);
  end match;

  cref := instCrefSubscripts(cref, scope, context, info);

  crefExp := match cref
    case ComponentRef.CREF()
      then
        match ComponentRef.node(cref)
          case InstNode.COMPONENT_NODE()
            then instCrefComponent(cref, ComponentRef.node(cref), found_scope, info);
          case InstNode.CLASS_NODE()
            then if Class.isFunction(InstNode.getClass(ComponentRef.node(cref))) then
                   instCrefFunction(cref, found_scope, context, info)
                 else
                   instCrefTypename(cref, ComponentRef.node(cref), info);
          // Allow using undeclared expandable connector variables in annotations,
          // needed by e.g. Curve.
          case InstNode.NAME_NODE() guard InstContext.inAnnotation(context)
            then Expression.CREF(Type.UNKNOWN(), ComponentRef.appendScope(found_scope, cref));
          else
            algorithm
              Error.terminate(getInstanceName() + " got invalid instance node", sourceInfo());
            then
              fail();
        end match;

    else Expression.CREF(Type.UNKNOWN(), cref);
  end match;
end instCref;

function instScriptCref
  "In a script, a name can be a script variable, which stands for its value.
   Script variables shadow the top scope, e.g. a variable named size, but
   iterators shadow them and functions do not see them."
  input Absyn.ComponentRef absynCref;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Expression crefExp;
protected
  ScriptValue value;
  list<Absyn.Subscript> absyn_subs;
  list<Subscript> subs;
  Boolean is_var;
algorithm
  try
    (value, absyn_subs) := lookupScriptVariable(absynCref, scope);
    is_var := true;
  else
    is_var := false;
  end try;

  if not is_var then
    crefExp := instCref(absynCref, scope, context, info);
    return;
  end if;

  crefExp := match value
    case ScriptValue.LITERAL() then value.exp;
    case ScriptValue.VALUE()
      then instExp(BackendInterface.scriptValueExp(value.value, value.ty), scope, context, info);
    else instExp(BackendInterface.scriptValueExp(NFScriptVariables.toValue(value), DAE.T_UNKNOWN_DEFAULT),
      scope, context, info);
  end match;

  if not listEmpty(absyn_subs) then
    subs := list(instSubscript(Subscript.RAW_SUBSCRIPT(s), scope, context, info) for s in absyn_subs);

    // Indexing the array here, rather than once it is typed and evaluated,
    // makes reading an element independent of the array's size.
    if Expression.isArray(crefExp) and List.all(subs, isIntegerIndex) then
      NFScriptVariables.checkBounds(subs, crefExp,
        Dump.printComponentRefStr(AbsynUtil.crefStripLastSubs(absynCref)), info);
      crefExp := Expression.applySubscripts(subs, crefExp);
    else
      crefExp := Expression.SUBSCRIPTED_EXP(crefExp, subs, Type.UNKNOWN(), false);
    end if;
  end if;
end instScriptCref;

function lookupScriptVariable
  "The value of the script variable, or of the field of one, that a name
   refers to, and the subscripts on its last part. Fails if the name is not
   such a variable."
  input Absyn.ComponentRef cref;
  input InstNode scope;
  output ScriptValue value;
  output list<Absyn.Subscript> subs;
protected
  String name;
algorithm
  (name, subs) := match cref
    case Absyn.CREF_IDENT() then (cref.name, cref.subscripts);
    case Absyn.CREF_QUAL(subscripts = {}) then (cref.name, {});
  end match;

  true := isScriptVariableScope(name, scope);
  value := NFScriptVariables.get(name);

  () := match cref
    case Absyn.CREF_QUAL()
      algorithm
        (value, subs) := scriptFieldValue(cref.componentRef, value);
      then
        ();

    else ();
  end match;
end lookupScriptVariable;

function isScriptVariableScope
  "Whether a script variable with the given name can be seen in the scope: the
   top scope, or iterator scopes in it without an iterator of that name."
  input String name;
  input InstNode scope;
  output Boolean res = false;
protected
  InstNode s = scope;
  list<InstNode> locals;
algorithm
  while InstNode.isImplicit(s) loop
    InstNode.IMPLICIT_SCOPE(locals = locals) := s;

    if List.any(locals, function InstNode.isNamed(name = name)) then
      return;
    end if;

    s := InstNode.parent(s);
  end while;

  res := InstNode.isTopScope(s);
end isScriptVariableScope;

function scriptFieldValue
  input Absyn.ComponentRef cref "The name after the record.";
  input output ScriptValue value;
        output list<Absyn.Subscript> subs;
algorithm
  (value, subs) := match cref
    case Absyn.CREF_IDENT() then (NFScriptVariables.field(value, cref.name), cref.subscripts);
    case Absyn.CREF_QUAL(subscripts = {})
      then scriptFieldValue(cref.componentRef, NFScriptVariables.field(value, cref.name));
  end match;
end scriptFieldValue;

function isIntegerIndex
  input Subscript sub;
  output Boolean res;
algorithm
  res := match sub
    case Subscript.INDEX(index = Expression.INTEGER()) then true;
    else false;
  end match;
end isIntegerIndex;

function instCrefComponent
  input ComponentRef cref;
  input InstNode node;
  input InstNode scope;
  input SourceInfo info;
  output Expression crefExp;
protected
  Component comp;
algorithm
  comp := InstNode.component(node);

  crefExp := match comp
    case _ guard ComponentRef.isIterator(cref)
      algorithm
        checkUnsubscriptableCref(cref, info);
      then
        Expression.CREF(Type.UNKNOWN(), cref);

    case Component.ENUM_LITERAL()
      algorithm
        checkUnsubscriptableCref(cref, info);
      then
        comp.literal;

    case Component.TYPE_ATTRIBUTE()
      algorithm
        Error.addSourceMessage(Error.LOOKUP_VARIABLE_ERROR,
          {InstNode.name(node), InstNode.name(InstNode.parent(node))}, info);
      then
        fail();

    else Expression.CREF(Type.UNKNOWN(), ComponentRef.appendScope(scope, cref));
  end match;
end instCrefComponent;

function instCrefFunction
  input ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Expression crefExp;
protected
  ComponentRef fn_ref;
algorithm
  fn_ref := ComponentRef.appendScope(scope, cref, includeRoot = true);
  fn_ref := Function.instFunctionRef(fn_ref, context, info);
  crefExp := Expression.CREF(Type.UNKNOWN(), fn_ref);
end instCrefFunction;

function instCrefTypename
  input ComponentRef cref;
  input InstNode node;
  input SourceInfo info;
  output Expression crefExp;
protected
  Type ty;
algorithm
  checkUnsubscriptableCref(cref, info);
  ty := InstNode.getType(node);

  ty := match ty
    case Type.BOOLEAN() then Type.ARRAY(ty, {Dimension.BOOLEAN()});
    case Type.ENUMERATION() then Type.ARRAY(ty, {Dimension.ENUM(ty)});
    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown class node " +
         InstNode.name(node), sourceInfo());
      then
        fail();
  end match;

  crefExp := Expression.TYPENAME(ty);
end instCrefTypename;

function checkUnsubscriptableCref
  input ComponentRef cref;
  input SourceInfo info;
algorithm
  if ComponentRef.hasSubscripts(cref) then
    Error.addSourceMessage(Error.WRONG_NUMBER_OF_SUBSCRIPTS,
      {ComponentRef.toString(cref), String(listLength(ComponentRef.getSubscripts(cref))), "0"}, info);
    fail();
  end if;
end checkUnsubscriptableCref;

function instCrefSubscripts
  input output ComponentRef cref;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
algorithm
  () := match cref
    local
      ComponentRef rest_cr;

    case ComponentRef.CREF()
      algorithm
        if not listEmpty(cref.subscripts) then
          cref.subscripts := list(instSubscript(s, scope, context, info) for s in cref.subscripts);
        end if;

        rest_cr := instCrefSubscripts(cref.restCref, scope, context, info);
        if not referenceEq(rest_cr, cref.restCref) then
          cref.restCref := rest_cr;
        end if;
      then
        ();

    else ();
  end match;
end instCrefSubscripts;

function instSubscript
  input Subscript subscript;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Subscript outSubscript;
protected
  Expression exp;
  Absyn.Subscript absynSub;
algorithm
  Subscript.RAW_SUBSCRIPT(subscript = absynSub) := subscript;

  outSubscript := match absynSub
    case Absyn.Subscript.NOSUB() then Subscript.WHOLE();
    case Absyn.Subscript.SUBSCRIPT()
      algorithm
        exp := instExp(absynSub.subscript, scope, context, info);
      then
        Subscript.fromExp(exp);
  end match;
end instSubscript;

function instPartEvalFunction
  input Absyn.ComponentRef func;
  input Absyn.FunctionArgs funcArgs;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output Expression outExp;
protected
  ComponentRef fn_ref;
  list<Absyn.NamedArg> nargs;
  list<Expression> args;
  list<String> arg_names;
algorithm
  Absyn.FunctionArgs.FUNCTIONARGS(argNames = nargs) := funcArgs;
  outExp := instCref(func, scope, context, info);

  if not listEmpty(nargs) then
    fn_ref := Expression.toCref(outExp);
    args := list(instExp(arg.argValue, scope, context, info) for arg in nargs);
    arg_names := list(arg.argName for arg in nargs);
    outExp := Expression.PARTIAL_FUNCTION_APPLICATION(fn_ref, args, arg_names, Type.UNKNOWN());
  end if;
end instPartEvalFunction;

function instSections
  input InstNode node;
  input InstNode scope;
  input ConnectBreakTree.Tree connectBreaks;
  input InstContext.Type context;
  input output Sections sections;
protected
  SCode.Element el = InstNode.definition(node);
  SCode.ClassDef def;
algorithm
  sections := match el
    case SCode.CLASS(classDef = SCode.PARTS())
      then instSections2(el.classDef, scope, connectBreaks, context, sections);

    case SCode.CLASS(classDef = SCode.CLASS_EXTENDS(composition = def as SCode.PARTS()))
      then instSections2(def, scope, connectBreaks, context, sections);

    else sections;
  end match;
end instSections;

function instSections2
  input SCode.ClassDef parts;
  input InstNode scope;
  input ConnectBreakTree.Tree connectBreaks;
  input InstContext.Type context;
  input output Sections sections;
algorithm
  sections := match (parts, sections)
    local
      list<Equation> eq, ieq;
      list<Algorithm> alg, ialg;
      SCode.ExternalDecl ext_decl;
      InstContext.Type icontext;

    // allow non standard Modelica on a flag
    case(SCode.PARTS(externalDecl = SOME(ext_decl)), Sections.EXTERNAL())
      guard Error.nonStandardAccepted("nonStdMultipleExternalDeclarations")
      algorithm
        Error.addNonStandardWarning("nonStdMultipleExternalDeclarations",
          Error.MULTIPLE_SECTIONS_IN_FUNCTION, {InstNode.name(scope)}, InstNode.info(scope));
      then
        instExternalDecl(ext_decl, scope, context);

    case (_, Sections.EXTERNAL())
      guard SCodeUtil.classDefHasSections(parts, checkExternal = true)
      algorithm
        // Class with inherited external section that also contains other sections.
        Error.addMultiSourceMessage(Error.MULTIPLE_SECTIONS_IN_FUNCTION,
          {InstNode.name(scope)}, {sections.info, InstNode.info(scope)});
      then
        fail();

    case (SCode.PARTS(externalDecl = SOME(ext_decl)), _)
      algorithm
        if SCodeUtil.classDefHasSections(parts, checkExternal = false) or
           not Sections.isEmpty(sections) then
          // Class with external section that also contains or inherits other sections.
          Error.addSourceMessage(Error.MULTIPLE_SECTIONS_IN_FUNCTION,
            {InstNode.name(scope)}, InstNode.info(scope));
          fail();
        end if;
      then
        instExternalDecl(ext_decl, scope, context);

    case (SCode.PARTS(), _)
      algorithm
        icontext := InstContext.set(context, NFInstContext.INITIAL);

        eq := instEquations(parts.normalEquationLst, scope, connectBreaks, context);
        ieq := instEquations(parts.initialEquationLst, scope, connectBreaks, icontext);
        alg := instAlgorithmSections(parts.normalAlgorithmLst, scope, context);
        ialg := instAlgorithmSections(parts.initialAlgorithmLst, scope, icontext);
      then
        Sections.join(Sections.new(eq, ieq, alg, ialg), sections);

  end match;
end instSections2;

function instExternalDecl
  input SCode.ExternalDecl extDecl;
  input InstNode scope;
  input InstContext.Type context;
  output Sections sections;
algorithm
  sections := match extDecl
    local
      String name;
      String lang;
      list<Expression> args;
      ComponentRef ret_cref;
      SourceInfo info;

    case SCode.EXTERNALDECL()
      algorithm
        info := InstNode.info(scope);
        name := Util.getOptionOrDefault(extDecl.funcName, InstNode.name(scope));
        lang := Util.getOptionOrDefault(extDecl.lang, "C");
        checkExternalDeclLanguage(lang, info);
        args := list(instExp(arg, scope, context, info) for arg in extDecl.args);

        if isSome(extDecl.output_) then
          ret_cref := Lookup.lookupLocalComponent(Util.getOption(extDecl.output_), scope, context, info);
        else
          ret_cref := ComponentRef.EMPTY();
        end if;
      then
        Sections.EXTERNAL(name, args, ret_cref, lang, extDecl.annotation_, isSome(extDecl.funcName), info, {});

  end match;
end instExternalDecl;

function checkExternalDeclLanguage
  "Checks that the language declared for an external function is valid."
  input String language;
  input SourceInfo info;
algorithm
  () := match language
    // The specification also allows for C89, C99, and C11, but our code
    // generation only seems to support C.
    case "C" then ();
    case "FORTRAN 77" then ();
    // Not in the specification, but used by libraries and allowed by other tools.
    case "Fortran 77" then ();
    case "builtin" then ();
    else
      algorithm
        Error.addSourceMessage(Error.INVALID_EXTERNAL_LANGUAGE,
          {language}, info);
      then
        fail();
  end match;
end checkExternalDeclLanguage;

function instEquations
  input list<SCode.Equation> scodeEql;
  input InstNode scope;
  input ConnectBreakTree.Tree connectBreaks;
  input InstContext.Type context;
  output list<Equation> instEql = {};
algorithm
  if InstContext.inInstanceAPI(context) then
    for eq in filterInstanceAPIEquations(scodeEql) loop
      try
        instEql := instEquation(eq, scope, connectBreaks, context, instEql);
      else
      end try;
    end for;
  else
    for eq in scodeEql loop
      instEql := instEquation(eq, scope, connectBreaks, context, instEql);
    end for;
  end if;

  instEql := listReverseInPlace(instEql);
end instEquations;

function filterInstanceAPIEquations
  input list<SCode.Equation> eql;
  output list<SCode.Equation> outEql = {};
protected
  String name;
algorithm
  for eq in eql loop
    outEql := match eq
      case SCode.Equation.EQ_CONNECT() then eq :: outEql;

      case SCode.Equation.EQ_NORETCALL(exp = Absyn.Exp.CALL(function_ = Absyn.ComponentRef.CREF_IDENT(name = name)))
          guard name == "transition" or name == "initialState"
        then eq :: outEql;

      case SCode.Equation.EQ_FOR()
        algorithm
          eq.eEquationLst := filterInstanceAPIEquations(eq.eEquationLst);
        then
          if listEmpty(eq.eEquationLst) then outEql else eq :: outEql;

      case SCode.Equation.EQ_IF()
        algorithm
          eq.thenBranch := list(filterInstanceAPIEquations(eql) for eql in eq.thenBranch);
          eq.elseBranch := filterInstanceAPIEquations(eq.elseBranch);
        then
          if List.all(eq.thenBranch, listEmpty) and listEmpty(eq.elseBranch) then outEql else eq :: outEql;

      else outEql;
    end match;
  end for;

  outEql := listReverseInPlace(outEql);
end filterInstanceAPIEquations;

function instEquation
  input SCode.Equation scodeEq;
  input InstNode scope;
  input ConnectBreakTree.Tree connectBreaks;
  input InstContext.Type context;
  input output list<Equation> equations;
algorithm
  equations := match scodeEq
    local
      Expression exp1, exp2, exp3;
      Option<Expression> oexp;
      list<Expression> expl;
      list<Equation> eql;
      list<Equation.Branch> branches;
      SourceInfo info;
      InstNode for_scope, iter;
      ComponentRef lhs_cr, rhs_cr;
      InstContext.Type next_context;

    case SCode.Equation.EQ_EQUALS(info = info)
      algorithm
        exp1 := instExp(scodeEq.expLeft, scope, context, info);
        exp2 := instExp(scodeEq.expRight, scope, context, info);
      then
        Equation.makeEquality(exp1, exp2, Type.UNKNOWN(), makeSource(scodeEq.comment, info), scope) :: equations;

    case SCode.Equation.EQ_CONNECT(info = info)
      algorithm
        if InstContext.inInitial(context) then
          Error.addSourceMessage(Error.CONNECT_IN_INITIAL_EQUATION, {}, info);
          fail();
        elseif InstContext.inWhen(context) then
          Error.addSourceMessage(Error.CONNECT_IN_WHEN,
            {Dump.printComponentRefStr(scodeEq.crefLeft),
             Dump.printComponentRefStr(scodeEq.crefRight)}, info);
          fail();
        end if;

        if not ConnectBreakTree.isConnectBroken(scodeEq.crefLeft, scodeEq.crefRight, scope, connectBreaks) then
          next_context := InstContext.set(context, NFInstContext.CONNECT);
          lhs_cr := instConnectorCref(scodeEq.crefLeft, scope, next_context, info);
          rhs_cr := instConnectorCref(scodeEq.crefRight, scope, next_context, info);

          // Add the connection, unless either connector has been disabled with a 'break' modifier.
          if not (InstNode.isEmpty(ComponentRef.node(lhs_cr)) or InstNode.isEmpty(ComponentRef.node(rhs_cr))) then
            exp1 := Expression.CREF(Type.UNKNOWN(), lhs_cr);
            exp2 := Expression.CREF(Type.UNKNOWN(), rhs_cr);
            equations := Equation.CONNECT(exp1, exp2, InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;
          end if;
        end if;
      then
        equations;

    case SCode.Equation.EQ_FOR(info = info)
      algorithm
        oexp := instExpOpt(scodeEq.range, scope, context, info);
        checkIteratorShadowing(scodeEq.index, scope, scodeEq.info);
        (for_scope, iter) := addIteratorToScope(scodeEq.index, scope, scodeEq.info);
        next_context := InstContext.set(context, NFInstContext.FOR);
        eql := instEquations(scodeEq.eEquationLst, for_scope, connectBreaks, next_context);
      then
        Equation.FOR(iter, oexp, eql, InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    case SCode.Equation.EQ_IF(info = info)
      algorithm
        // Instantiate the conditions.
        expl := list(instExp(c, scope, context, info) for c in scodeEq.condition);

        // Instantiate each branch and pair it up with a condition.
        next_context := InstContext.set(context, NFInstContext.IF);
        branches := {};
        for branch in scodeEq.thenBranch loop
          eql := instEquations(branch, scope, connectBreaks, next_context);
          exp1 :: expl := expl;
          branches := Equation.makeBranch(exp1, eql) :: branches;
        end for;

        // Instantiate the else-branch, if there is one, and make it a branch
        // with condition true (so we only need a simple list of branches).
        if not listEmpty(scodeEq.elseBranch) then
          eql := instEquations(scodeEq.elseBranch, scope, connectBreaks, next_context);
          branches := Equation.makeBranch(Expression.BOOLEAN(true), eql) :: branches;
        end if;
      then
        Equation.IF(listReverse(branches), InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    case SCode.Equation.EQ_WHEN(info = info)
      algorithm
        if InstContext.inWhen(context) then
          Error.addSourceMessageAndFail(Error.NESTED_WHEN, {}, info);
        elseif InstContext.inInitial(context) then
          Error.addSourceMessageAndFail(Error.INITIAL_WHEN, {}, info);
        end if;

        next_context := InstContext.set(context, NFInstContext.WHEN);
        exp1 := instExp(scodeEq.condition, scope, context, info);
        eql := instEquations(scodeEq.eEquationLst, scope, connectBreaks, next_context);
        branches := {Equation.makeBranch(exp1, eql)};

        for branch in scodeEq.elseBranches loop
          exp1 := instExp(Util.tuple21(branch), scope, context, info);
          eql := instEquations(Util.tuple22(branch), scope, connectBreaks, next_context);
          branches := Equation.makeBranch(exp1, eql) :: branches;
        end for;
      then
        Equation.WHEN(listReverse(branches), InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    case SCode.Equation.EQ_ASSERT(info = info)
      algorithm
        exp1 := instExp(scodeEq.condition, scope, context, info);
        exp2 := instExp(scodeEq.message, scope, context, info);
        exp3 := instExp(scodeEq.level, scope, context, info);
      then
        Equation.ASSERT(exp1, exp2, exp3, InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    case SCode.Equation.EQ_TERMINATE(info = info)
      algorithm
        exp1 := instExp(scodeEq.message, scope, context, info);
      then
        Equation.TERMINATE(exp1, InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    case SCode.Equation.EQ_REINIT(info = info)
      algorithm
        if not InstContext.inWhen(context) then
          Error.addSourceMessage(Error.REINIT_NOT_IN_WHEN, {}, info);
          fail();
        end if;

        exp1 := instExp(scodeEq.cref, scope, context, info);
        exp2 := instExp(scodeEq.expReinit, scope, context, info);
      then
        Equation.REINIT(exp1, exp2, InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    case SCode.Equation.EQ_NORETCALL(info = info)
      algorithm
        exp1 := instExp(scodeEq.exp, scope, context, info);
      then
        Equation.NORETCALL(exp1, InstNode.identityCell(scope), makeSource(scodeEq.comment, info)) :: equations;

    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown equation", sourceInfo());
      then
        fail();

  end match;
end instEquation;

function instConnectorCref
  input Absyn.ComponentRef absynCref;
  input InstNode scope;
  input InstContext.Type context;
  input SourceInfo info;
  output ComponentRef cref;
protected
  InstNode found_scope;
algorithm
  (cref, found_scope) := Lookup.lookupConnector(absynCref, scope, context, info);
  cref := instCrefSubscripts(cref, scope, context, info);
  cref := ComponentRef.appendScope(found_scope, cref);
end instConnectorCref;

function makeSource
  input SCode.Comment comment;
  input SourceInfo info;
  output DAE.ElementSource source;
algorithm
  source := DAE.ElementSource.SOURCE(info, {}, DAE.NOCOMPPRE(), {}, {}, {}, {comment});
end makeSource;

function instAlgorithmSections
  input list<SCode.AlgorithmSection> algorithmSections;
  input InstNode scope;
  input InstContext.Type context;
  output list<Algorithm> algs;
algorithm
  if InstContext.inInstanceAPI(context) then
    algs := {};
  else
    algs := list(instAlgorithmSection(alg, scope, context) for alg in algorithmSections);
  end if;
end instAlgorithmSections;

function instAlgorithmSection
  input SCode.AlgorithmSection algorithmSection;
  input InstNode scope;
  input InstContext.Type context;
  output Algorithm alg;
protected
  list<Statement> statements;
algorithm
  // collect inputs and outputs later when types are computed properly
  statements := instStatements(algorithmSection.statements, scope, context);
  alg := Algorithm.ALGORITHM(statements, {}, {}, NONE(), InstNode.identityCell(scope), DAE.emptyElementSource);
end instAlgorithmSection;

function instStatements
  input list<SCode.Statement> scodeStmtl;
  input InstNode scope;
  input InstContext.Type context;
  output list<Statement> statements;
algorithm
  statements := list(instStatement(stmt, scope, context) for stmt in scodeStmtl);
end instStatements;

function instStatement
  input SCode.Statement scodeStmt;
  input InstNode scope;
  input InstContext.Type context;
  output Statement statement;
algorithm
  statement := match scodeStmt
    local
      Expression exp1, exp2, exp3;
      Option<Expression> oexp;
      list<Statement> stmtl;
      list<tuple<Expression, list<Statement>>> branches;
      SourceInfo info;
      InstNode for_scope, iter;
      InstContext.Type next_context;

    case SCode.Statement.ALG_ASSIGN(info = info)
      algorithm
        exp1 := instExp(scodeStmt.assignComponent, scope, context, info);
        checkAssignmentRestriction(exp1, info);
        exp2 := instExp(scodeStmt.value, scope, context, info);
      then
        Statement.ASSIGNMENT(exp1, exp2, Type.UNKNOWN(), makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_FOR(info = info)
      algorithm
        oexp := instExpOpt(scodeStmt.range, scope, context, info);
        (for_scope, iter) := addIteratorToScope(scodeStmt.index, scope, info);
        next_context := InstContext.set(context, NFInstContext.FOR);
        stmtl := instStatements(scodeStmt.forBody, for_scope, next_context);
      then
        Statement.FOR(iter, oexp, stmtl, Statement.ForType.NORMAL(), makeSource(scodeStmt.comment, info), {});

    case SCode.Statement.ALG_PARFOR(info = info)
      algorithm
        oexp := instExpOpt(scodeStmt.range, scope, context, info);
        (for_scope, iter) := addIteratorToScope(scodeStmt.index, scope, info);
        next_context := InstContext.set(context, NFInstContext.FOR);
        stmtl := instStatements(scodeStmt.parforBody, for_scope, next_context);
      then
        Statement.FOR(iter, oexp, stmtl, Statement.ForType.PARALLEL({}), makeSource(scodeStmt.comment, info), {});

    case SCode.Statement.ALG_IF(info = info)
      algorithm
        branches := {};
        next_context := InstContext.set(context, NFInstContext.FOR);

        for branch in (scodeStmt.boolExpr, scodeStmt.trueBranch) :: scodeStmt.elseIfBranch loop
          exp1 := instExp(Util.tuple21(branch), scope, context, info);
          stmtl := instStatements(Util.tuple22(branch), scope, next_context);
          branches := (exp1, stmtl) :: branches;
        end for;

        if not listEmpty(scodeStmt.elseBranch) then
          stmtl := instStatements(scodeStmt.elseBranch, scope, next_context);
          branches := (Expression.BOOLEAN(true), stmtl) :: branches;
        end if;
      then
        Statement.IF(listReverse(branches), makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_WHEN_A(info = info)
      algorithm
        if not InstContext.inValidWhenScope(context) then
          if InstContext.inWhen(context) then
            Error.addSourceMessageAndFail(Error.NESTED_WHEN, {}, info);
          elseif InstContext.inInitial(context) then
            Error.addSourceMessageAndFail(Error.INITIAL_WHEN, {}, info);
          else
            Error.addSourceMessageAndFail(Error.INVALID_WHEN_STATEMENT_CONTEXT, {}, info);
          end if;
        end if;

        branches := {};
        for branch in scodeStmt.branches loop
          exp1 := instExp(Util.tuple21(branch), scope, context, info);
          next_context := InstContext.set(context, NFInstContext.WHEN);
          stmtl := instStatements(Util.tuple22(branch), scope, next_context);
          branches := (exp1, stmtl) :: branches;
        end for;
      then
        Statement.WHEN(listReverse(branches), makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_ASSERT(info = info)
      algorithm
        exp1 := instExp(scodeStmt.condition, scope, context, info);
        exp2 := instExp(scodeStmt.message, scope, context, info);
        exp3 := instExp(scodeStmt.level, scope, context, info);
      then
        Statement.ASSERT(exp1, exp2, exp3, makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_TERMINATE(info = info)
      algorithm
        exp1 := instExp(scodeStmt.message, scope, context, info);
      then
        Statement.TERMINATE(exp1, makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_REINIT(info = info)
      algorithm
        if not Error.addNonStandardMessage("reinitInAlgorithms", Error.REINIT_IN_ALGORITHM, {}, info) then
          fail();
        end if;

        if not InstContext.inWhen(context) then
          Error.addSourceMessage(Error.REINIT_NOT_IN_WHEN, {}, info);
          fail();
        end if;

        exp1 := instExp(scodeStmt.cref, scope, context, info);
        exp2 := instExp(scodeStmt.newValue, scope, context, info);
      then
        Statement.REINIT(exp1, exp2, makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_NORETCALL(info = info)
      algorithm
        exp1 := instExp(scodeStmt.exp, scope, context, info);
      then
        Statement.NORETCALL(exp1, makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_WHILE(info = info)
      algorithm
        exp1 := instExp(scodeStmt.boolExpr, scope, context, info);
        next_context := InstContext.set(context, NFInstContext.WHILE);
        stmtl := instStatements(scodeStmt.whileBody, scope, next_context);
      then
        Statement.WHILE(exp1, stmtl, makeSource(scodeStmt.comment, info));

    case SCode.Statement.ALG_RETURN()
      algorithm
        if not InstContext.inFunction(context) then
          Error.addSourceMessage(Error.RETURN_OUTSIDE_FUNCTION, {}, scodeStmt.info);
          fail();
        end if;
      then
        Statement.RETURN(makeSource(scodeStmt.comment, scodeStmt.info));

    case SCode.Statement.ALG_BREAK()
      algorithm
        if not InstContext.inLoop(context) then
          Error.addSourceMessage(Error.BREAK_OUTSIDE_LOOP, {}, scodeStmt.info);
          fail();
        end if;
      then
        Statement.BREAK(makeSource(scodeStmt.comment, scodeStmt.info));

    else
      algorithm
        Error.terminate(getInstanceName() + " got unknown statement", sourceInfo());
      then
        fail();

  end match;
end instStatement;

function checkAssignmentRestriction
  input Expression lhs;
  input SourceInfo info;
protected
  InstNode node;
  Restriction res;
algorithm
  () := match lhs
    case Expression.CREF()
      guard ComponentRef.isIterator(lhs.cref)
      algorithm
        // Give an error if assigning to an iterator.
        Error.addSourceMessage(Error.ASSIGN_ITERATOR_ERROR,
          {ComponentRef.toString(lhs.cref)}, info);
      then
        fail();

    case Expression.CREF()
      guard ComponentRef.isCref(lhs.cref)
      algorithm
        node := ComponentRef.node(lhs.cref);
        res := Class.restriction(InstNode.getClass(node));

        () := match res
          case Restriction.CLOCK() then ();
          case Restriction.CONNECTOR() then ();
          case Restriction.ENUMERATION() then ();
          case Restriction.RECORD() then ();
          case Restriction.TYPE() then ();
          else
            algorithm
              Error.addSourceMessage(Error.INVALID_SPECIALIZATION_IN_ASSIGNMENT,
                {InstNode.name(node), Restriction.toString(res)}, info);
            then
              fail();
        end match;
      then
        ();

    case Expression.TUPLE()
      algorithm
        for e in lhs.elements loop
          checkAssignmentRestriction(e, info);
        end for;
      then
        ();

    else ();
  end match;
end checkAssignmentRestriction;

function addIteratorToScope
  input String name;
  input output InstNode scope;
  input SourceInfo info;
  input Type iter_type = Type.UNKNOWN();
        output InstNode iterator;
protected
  Component iter_comp;
algorithm
  scope := InstNode.openImplicitScope(scope);
  iter_comp := Component.ITERATOR(iter_type, Variability.CONTINUOUS, info);
  iterator := InstNode.fromComponent(name, iter_comp, scope);
  scope := InstNode.addIterator(iterator, scope);
end addIteratorToScope;

function checkIteratorShadowing
  "Gives a warning if the given iterator name is already used in an outer
   implicit scope."
  input String name;
  input InstNode scope;
  input SourceInfo info;
algorithm
  () := match scope
    case InstNode.IMPLICIT_SCOPE()
      algorithm
        for iter in scope.locals loop
          if InstNode.name(iter) == name then
            Error.addMultiSourceMessage(Error.SHADOWED_ITERATOR,
              {name}, {InstNode.info(iter), info});
            return;
          end if;
        end for;
      then
        ();

    else ();
  end match;
end checkIteratorShadowing;

function insertGeneratedInners
  "Inner elements can be generated automatically during instantiation if they're
   missing, and are stored in the cache of the top scope since that's easily
   accessible during lookup. This function copies any such inner elements into
   the class we're instantiating, so that they are typed and flattened properly."
  input InstNode node;
  input InstNode topScope;
  input InstContext.Type context;
protected
  UnorderedMap<String, InstNode> generated_inners;
  list<Mutable<InstNode>> inner_comps;
  InstNode n;
  String name, str;
  Class cls;
  ClassTree cls_tree;
  InstNode base_node;
algorithm
  InstNodeType.TOP_SCOPE(generatedInners = generated_inners) := InstNode.nodeType(topScope);

  // No inners => nothing more to do.
  if UnorderedMap.isEmpty(generated_inners) then
    return;
  end if;

  inner_comps := {};

  for n in UnorderedMap.valueArray(generated_inners) loop
    name := InstNode.name(n);
    checkTopLevelOuter(name, n, node, context);

    // Always print a warning that an inner element was automatically generated.
    if not InstContext.inInstanceAPI(context) then
      Error.addSourceMessage(Error.MISSING_INNER_ADDED,
        {InstNode.typeName(n), name}, InstNode.info(n));
    end if;

    // Only components needs to be added to the class, since classes are
    // not part of the flat class.
    if InstNode.isComponent(n) then
      // The component might have been instantiated during lookup, otherwise do
      // it here (instComponent will skip already instantiated components).
      instComponent(n, NFAttributes.DEFAULT_ATTR, Modifier.NOMOD(), true, 0, NFInstContext.CLASS);

      // If the component's class has a missingInnerMessage annotation, use it
      // to give a diagnostic message.
      if not InstContext.inInstanceAPI(context) then
        try
          SOME(Absyn.STRING(str)) := SCodeUtil.lookupElementAnnotationBinding(
            InstNode.definition(InstNode.classScope(n)), "missingInnerMessage");
          Error.addSourceMessage(Error.MISSING_INNER_MESSAGE, {System.unescapedString(str)}, InstNode.info(n));
        else
        end try;
      end if;

      // Add the instantiated component to the list.
      inner_comps := Mutable.create(n) :: inner_comps;
    end if;
  end for;

  // If we found any components, add them to the component list of the class tree.
  if not listEmpty(inner_comps) then
    base_node := Class.lastBaseClass(node);
    cls := InstNode.getClass(base_node);
    cls_tree := ClassTree.appendComponentsToInstTree(inner_comps, Class.classTree(cls));
    InstNode.updateClass(Class.setClassTree(cls_tree, cls), base_node);
  end if;
end insertGeneratedInners;

function checkTopLevelOuter
  input String name;
  input InstNode outerNode;
  input InstNode scope;
  input InstContext.Type context;
protected
  InstNode node;
  Boolean is_error;
algorithm
  if InstContext.inInstanceAPI(context) then
    return;
  end if;

  try
    node := Lookup.lookupSimpleName(name, scope, context);

    if InstNode.isInner(node) then
      if InstContext.inRelaxed(context) then
        Error.addSourceMessage(Error.TOP_LEVEL_OUTER, {name}, InstNode.info(node));
        is_error := false;
      else
        is_error := not Error.addNonStandardMessage("nonStdTopLevelOuter", Error.TOP_LEVEL_OUTER, {name}, InstNode.info(node));
      end if;
    else
      Error.addMultiSourceMessage(Error.MISSING_INNER_NAME_CONFLICT,
        {name}, {InstNode.info(node), InstNode.info(outerNode)});
      is_error := true;
    end if;
  else
    is_error := false;
  end try;

  if is_error then
    fail();
  end if;
end checkTopLevelOuter;

function updateImplicitVariability
  input InstNode node;
  input Boolean parentEval;
  input InstContext.Type context;
  input output list<String> evaluated = {} "Parameters evaluated since they are in Global.structuralParameters.";
protected
  Class cls = InstNode.getClass(node);
  ClassTree cls_tree;
algorithm
  () := match cls
    case Class.INSTANCED_CLASS(elements = cls_tree as ClassTree.FLAT_TREE())
      algorithm
        for c in cls_tree.components loop
          evaluated := updateImplicitVariabilityComp(c, parentEval, context, evaluated);
        end for;

        Sections.apply(cls.sections,
          function updateImplicitVariabilityEq(inWhen = false),
          updateImplicitVariabilityAlg);
      then
        ();

    case Class.EXPANDED_DERIVED()
      algorithm
        for dim in cls.dims loop
          Structural.markDimension(dim);
        end for;

        evaluated := updateImplicitVariability(cls.baseClass, parentEval, context, evaluated);
      then
        ();

    case Class.INSTANCED_BUILTIN(elements = cls_tree as ClassTree.FLAT_TREE())
      algorithm
        for c in cls_tree.components loop
          evaluated := updateImplicitVariabilityComp(c, parentEval, context, evaluated);
        end for;
      then
        ();

    else ();
  end match;
end updateImplicitVariability;

function isForcedStructural
  "Whether translateModel asked to evaluate the parameter, see Global.structuralParameters."
  input InstNode node;
  output Boolean res;
protected
  list<String> names = getGlobalRoot(Global.structuralParameters);
algorithm
  res := not listEmpty(names) and listMember(AbsynUtil.pathString(InstNode.scopePath(node)), names);
end isForcedStructural;

function updateImplicitVariabilityComp
  input InstNode component;
  input Boolean parentEval;
  input InstContext.Type context;
  input output list<String> evaluated;
protected
  InstNode node;
  Component c;
algorithm
  if InstNode.isEmpty(component) then
    return;
  end if;

  node := InstNode.resolveOuter(component);
  c := InstNode.component(node);

  () := match c
    local
      Binding binding, condition;
      Option<Boolean> opt_eval;
      Boolean eval, forced;

    case Component.COMPONENT(binding = binding, condition = condition)
      algorithm
        opt_eval := Component.getEvaluateAnnotation(c);
        eval := Util.getOptionOrDefault(opt_eval, false);

        if isSome(opt_eval) and not eval and c.attributes.variability == Variability.PARAMETER then
          // If the component is a parameter with Evaluate=false,
          // mark it as non-structural to try to avoid it being evaluated.
          InstNode.updateComponent(Component.setVariability(Variability.NON_STRUCTURAL_PARAMETER, c), node);
        else
          // Otherwise check if we should mark it as structural.
          forced := not eval and c.attributes.variability == Variability.PARAMETER and isForcedStructural(node);
          // The backend already evaluated the binding of a forced parameter, however deep it is.
          if Structural.isStructuralComponent(c, c.attributes, binding, node, eval or forced, parentEval, context,
               maxDepth = if forced then 100 else 4) then
            Structural.markComponent(c, node);

            if Binding.isUnbound(binding) then
              Structural.markRecordFieldBinding(node);
            end if;

            if forced then
              evaluated := AbsynUtil.pathString(InstNode.scopePath(node)) :: evaluated;
            end if;
          end if;
        end if;

        // Parameters used in array dimensions are structural.
        for dim in Type.arrayDims(c.ty) loop
          Structural.markDimension(dim);
        end for;

        // Parameters that determine the size of a component binding are structural.
        if Binding.isBound(binding) then
          Structural.markExpSize(Binding.getUntypedExp(binding));
        end if;

        // Parameters used in a component condition are structural.
        if Binding.isBound(condition) then
          Structural.markExp(Binding.getUntypedExp(condition));
        end if;

        if not InstNode.isEmpty(c.classInst) then
          evaluated := updateImplicitVariability(c.classInst, eval or parentEval, context, evaluated);
        end if;
      then
        ();

    case Component.TYPE_ATTRIBUTE()
      guard listMember(InstNode.name(component), {"fixed", "stateSelect"})
      algorithm
        binding := Modifier.binding(c.modifier);

        if Binding.isBound(binding) then
          Structural.markExp(Binding.getUntypedExp(binding));
        end if;
      then
        ();

    else ();
  end match;
end updateImplicitVariabilityComp;

function updateImplicitVariabilityEql
  input list<Equation> eql;
  input Boolean inWhen = false;
algorithm
  for eq in eql loop
    updateImplicitVariabilityEq(eq, inWhen);
  end for;
end updateImplicitVariabilityEql;

function updateImplicitVariabilityEq
  input Equation eq;
  input Boolean inWhen = false;
algorithm
  () := match eq
    local

    case Equation.EQUALITY()
      algorithm
        if inWhen then
          markImplicitWhenExp(eq.lhs);
        end if;
      then
        ();

    case Equation.CONNECT()
      algorithm
        Structural.markSubscriptsInExp(eq.lhs);
        Structural.markSubscriptsInExp(eq.rhs);
      then
        ();

    case Equation.FOR()
      algorithm
        updateImplicitVariabilityEql(eq.body, inWhen);
      then
        ();

    case Equation.IF()
      algorithm
        for branch in eq.branches loop
          () := match branch
            case Equation.Branch.BRANCH()
              algorithm
                updateImplicitVariabilityEql(branch.body, inWhen);
              then
                ();
          end match;
        end for;
      then
        ();

    case Equation.WHEN()
      algorithm
        for branch in eq.branches loop
          () := match branch
            case Equation.Branch.BRANCH()
              algorithm
                updateImplicitVariabilityEql(branch.body, inWhen = true);
              then
                ();
          end match;
        end for;
      then
        ();

    else ();
  end match;
end updateImplicitVariabilityEq;

function updateImplicitVariabilityAlg
  input Algorithm alg;
algorithm
  updateImplicitVariabilityStmts(alg.statements);
end updateImplicitVariabilityAlg;

function updateImplicitVariabilityStmts
  input list<Statement> stmtl;
  input Boolean inWhen = false;
algorithm
  for s in stmtl loop
    updateImplicitVariabilityStmt(s, inWhen);
  end for;
end updateImplicitVariabilityStmts;

function updateImplicitVariabilityStmt
  input Statement stmt;
  input Boolean inWhen;
algorithm
  () := match stmt
    case Statement.ASSIGNMENT()
      algorithm
        if inWhen then
          markImplicitWhenExp(stmt.lhs);
        end if;
      then
        ();

    case Statement.FOR()
      algorithm
        // 'when' is not allowed in 'for', so we only need to keep going if
        // we're already in a 'when'.
        if inWhen then
          updateImplicitVariabilityStmts(stmt.body, true);
        end if;
      then
        ();

    case Statement.IF()
      algorithm
        // 'when' is not allowed in 'if', so we only need to keep going if
        // we're already in a 'when.
        if inWhen then
          for branch in stmt.branches loop
            updateImplicitVariabilityStmts(Util.tuple22(branch), true);
          end for;
        end if;
      then
        ();

    case Statement.WHEN()
      algorithm
        for branch in stmt.branches loop
          updateImplicitVariabilityStmts(Util.tuple22(branch), true);
        end for;
      then
        ();

    case Statement.WHILE()
      algorithm
        // 'when' is not allowed in 'while', so we only need to keep going if
        // we're already in a 'when.
        if inWhen then
          updateImplicitVariabilityStmts(stmt.body, true);
        end if;
      then
        ();

    else ();
  end match;
end updateImplicitVariabilityStmt;

function markImplicitWhenExp
  input Expression exp;
algorithm
  Expression.apply(exp, markImplicitWhenExp_traverser);
end markImplicitWhenExp;

function markImplicitWhenExp_traverser
  input Expression exp;
algorithm
  () := match exp
    local
      InstNode node;
      Component comp;

    case Expression.CREF(cref = ComponentRef.CREF())
      algorithm
        node := ComponentRef.node(exp.cref);

        if InstNode.isComponent(node) then
          comp := InstNode.component(node);

          if Component.variability(comp) == Variability.CONTINUOUS then
            comp := Component.setVariability(Variability.IMPLICITLY_DISCRETE, comp);
            InstNode.updateComponent(comp, node);
          end if;
        end if;
      then
        ();

    else ();
  end match;
end markImplicitWhenExp_traverser;

function checkPartialClass
  input InstNode node;
  input InstContext.Type context;
algorithm
  if InstNode.isPartial(node) and not InstContext.inRelaxed(context) then
    Error.addSourceMessage(Error.INST_PARTIAL_CLASS,
      {InstNode.name(node)}, InstNode.info(node));
    fail();
  end if;
end checkPartialClass;

function checkInstanceRestriction
  input InstNode node;
  input Absyn.Path path;
  input InstContext.Type context;
protected
  SCode.Element elem;
algorithm
  if InstContext.inRelaxed(context) then
    return;
  end if;

  elem := InstNode.definition(node);

  if SCodeUtil.isFunction(elem) or SCodeUtil.isPackage(elem) then
    Error.addSourceMessage(Error.INST_INVALID_RESTRICTION,
      {AbsynUtil.pathString(path),
       SCodeDump.restrString(SCodeUtil.getClassRestriction(elem))},
      InstNode.info(node));
    fail();
  end if;
end checkInstanceRestriction;

annotation(__OpenModelica_Interface="nf_frontend");
end NFInst;

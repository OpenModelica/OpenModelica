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

encapsulated package NFRecord
" file:        NFRecord.mo
  package:     NFRecord
  description: package for handling records.


  Functions used by NFInst for handling records.
"

import Attributes = NFAttributes;
import BaseModelica;
import Binding = NFBinding;
import Class = NFClass;
import Component = NFComponent;
import NFComponent.ComponentState;
import Dimension = NFDimension;
import Expression = NFExpression;
import NFInstNode.InstNode;
import NFInstNode.InstNodeType;
import Type = NFType;
import Subscript = NFSubscript;
import InstContext = NFInstContext;
import IOStream;

protected
import Absyn;
import AbsynUtil;
import Config;
import DAE;
import Error;
import List;
import SCode;
import SCodeUtil;
import Util;
import Inst = NFInst;
import NFInst.InstSettings;
import Lookup = NFLookup;
import TypeCheck = NFTypeCheck;
import Typing = NFTyping;
import EvalConstants = NFEvalConstants;
import NFPrefixes.Direction;
import NFPrefixes.Variability;
import NFPrefixes.Visibility;
import NFFunction.{Function, FunctionStatus};
import NFClassTree.ClassTree;
import NFFlatten.FunctionTree;
import NFSections.Sections;
import ComplexType = NFComplexType;
import ComponentRef = NFComponentRef;
import MetaModelica.Dangerous.listReverseInPlace;
import UnorderedMap;
import UnorderedSet;

public

encapsulated uniontype Field
  record INPUT
    String name;
  end INPUT;

  record LOCAL
    String name;
  end LOCAL;

  function isInput
    input Field field;
    output Boolean isInput;
  algorithm
    isInput := match field
      case INPUT() then true;
      else false;
    end match;
  end isInput;

  function name
    input Field field;
    output String name;
  algorithm
    name := match field
      case INPUT() then field.name;
      case LOCAL() then field.name;
    end match;
  end name;
end Field;

function instRecord
  input InstNode node;
  input InstContext.Type context = NFInstContext.NO_CONTEXT;
  output InstNode recordNode;
protected
  InstContext.Type next_context;
algorithm
  // The node we get is usually a record instance, with applied modifiers and so on.
  // So the first thing we do is to create a "pure" instance of the record.

  // TODO: The lookup will fail for records declared in redeclare modifiers,
  //       since the parent will be the class scope of the modifier instead of
  //       the element being modified. In that case we just reinstantiate the
  //       record completely, but this probably isn't entirely correct. We
  //       should make the expanded but not fully instantiated class available
  //       here somehow.
  try
    recordNode := Lookup.lookupLocalSimpleName(InstNode.name(node), InstNode.classScope(InstNode.parent(node)));
    true := referenceEq(InstNode.definition(node), InstNode.definition(recordNode));
  else
    recordNode := InstNode.replaceClass(Class.NOT_INSTANTIATED(), node);
  end try;

  next_context := InstContext.set(context, NFInstContext.RELAXED);
  next_context := InstContext.set(next_context, NFInstContext.FUNCTION);
  recordNode := InstNode.makeRootClass(recordNode, InstNode.parent(node));
  recordNode := Inst.instantiate(recordNode, context = next_context);
  Inst.instExpressions(recordNode, context = next_context, settings = InstSettings.create());
end instRecord;

function instDefaultConstructor
  input Absyn.Path path;
  input output InstNode node;
  input InstContext.Type context;
  input SourceInfo info;
protected
  list<InstNode> inputs, locals, all_params;
  DAE.FunctionAttributes attr;
  Pointer<FunctionStatus> status;
  InstNode ctor_node, out_rec;
  Component out_comp;
  Class ctor_cls;
algorithm
  ctor_node := instRecord(node, context);

  // Collect the record fields.
  (inputs, locals, all_params) := collectRecordParams(ctor_node);

  // TODO: The local fields can contain depenencies on each other which requires
  //       reordering them such that they can be initialized before they're used.
  //       But the code generation uses the type of the record constructor both
  //       for generating the record struct and the record constructor, so we
  //       can't currently reorder variables here without also messing up the
  //       order of the record itself.
  //sorted_locals := Function.sortLocals(locals, info);
  //all_params := listAppend(inputs, sorted_locals);

  // Create the output record element, using the instance created above as both parent and type.
  out_comp := Component.COMPONENT(ctor_node, Type.UNTYPED(node, listArray({})),
                NFBinding.EMPTY_BINDING, NFBinding.EMPTY_BINDING,
                NFAttributes.OUTPUT_ATTR, SCode.noComment,
                ComponentState.FullyInstantiated, Absyn.dummyInfo);
  out_rec := InstNode.fromComponent("$out" + InstNode.name(ctor_node), out_comp, ctor_node);

  // Make a record constructor class and create a node for the constructor.
  ctor_cls := Class.makeRecordConstructor(all_params, out_rec);
  // A new entity, not an update of the record: it must not publish itself
  // into the record's identity cell, or the record's own type resolves here.
  ctor_node := InstNode.reidentify(InstNode.replaceClass(ctor_cls, ctor_node));
  InstNode.classApply(ctor_node, Class.setType, Type.COMPLEX(InstNode.identityCell(ctor_node), ComplexType.CLASS()));

  // Create the constructor function and add it to the function cache.
  attr := DAE.FUNCTION_ATTRIBUTES_DEFAULT;
  status := Pointer.create(FunctionStatus.INITIAL);
  InstNode.cacheAddFunc(node, Function.FUNCTION(path, InstNode.handle(ctor_node), inputs, {InstNode.handle(out_rec)}, locals,
  NONE(), {}, Type.UNKNOWN(), attr, {}, {}, listArray({}), status, Pointer.create(0), Pointer.create(DAE.SideEffects.UNKNOWN)), false);
end instDefaultConstructor;

function checkLocalFieldOrder
  "Checks if the local variables in a record constructor requires reordering,
   and issues an error in that case since we can't handle it yet."
  input list<InstNode> locals;
  input InstNode recNode;
  input SourceInfo info;
protected
  UnorderedSet<InstNode> locals_set;
  list<InstNode> locs, deps;
  InstNode loc;
algorithm
  if listLength(locals) <= 1 then
    return;
  end if;

  loc :: locs := listReverse(locals);
  locals_set := UnorderedSet.fromList({loc}, InstNode.hash, InstNode.refEqual);

  for l in locs loop
    deps := Function.getLocalDependencies(l, locals_set);

    if not listEmpty(deps) then
      Error.addSourceMessage(Error.UNSUPPORTED_RECORD_REORDERING,
        {InstNode.name(recNode)}, info);
      fail();
    end if;

    UnorderedSet.add(l, locals_set);
  end for;
end checkLocalFieldOrder;

function collectRecordParams
  input InstNode recNode;
  output list<InstNode> inputs = {};
  output list<InstNode> locals = {};
  output list<InstNode> allParams = {};
protected
  InstNode comp;
  array<InstNode> comps;
  array<Mutable<InstNode>> pcomps;
  ClassTree tree;
algorithm
  tree := Class.classTree(InstNode.getClass(recNode));

  () := match tree
    case ClassTree.FLAT_TREE(components = comps)
      algorithm
        for i in arrayLength(comps):-1:1 loop
          comp := comps[i];
          (inputs, locals) := collectRecordParam(comp, inputs, locals);
          allParams := comp :: allParams;
        end for;
      then
        ();

    case ClassTree.INSTANTIATED_TREE(components = pcomps)
      algorithm
        for i in arrayLength(pcomps):-1:1 loop
          comp := Mutable.access(pcomps[i]);
          (inputs, locals) := collectRecordParam(comp, inputs, locals);
          allParams := comp :: allParams;
        end for;
      then
        ();

    else
      algorithm
        Error.terminate(getInstanceName() + " got non-instantiated function", sourceInfo());
      then
        fail();

  end match;
end collectRecordParams;

function collectRecordParam
  input InstNode component;
  input output list<InstNode> inputs;
  input output list<InstNode> locals;
protected
  Component comp;
  InstNode comp_node = InstNode.resolveInner(component);
algorithm
  if InstNode.isProtected(comp_node) then
    locals := comp_node :: locals;
    return;
  end if;

  comp := InstNode.component(comp_node);

  if Component.isFinal(comp) then
    setFieldDirection(comp_node, Direction.NONE);
    locals := comp_node :: locals;
  else
    setFieldDirection(comp_node, Direction.INPUT);
    InstNode.componentApply(comp_node, Component.setVariability, Variability.CONTINUOUS);
    inputs := comp_node :: inputs;
  end if;
end collectRecordParam;

function setFieldDirection
  input InstNode field;
  input Direction direction;
algorithm
  InstNode.componentApply(field, Component.setDirection, direction);
end setFieldDirection;

function collectRecordFields
  input InstNode recNode;
  output array<Field> fields;
  output UnorderedMap<String, Integer> indexMap;
protected
  list<Field> field_lst;
  ClassTree tree;
algorithm
  tree := Class.classTree(InstNode.getClass(recNode));
  field_lst := ClassTree.foldComponents(tree, collectRecordField, {});
  fields := listArray(listReverseInPlace(field_lst));
  indexMap := UnorderedMap.new<Integer>(stringHashDjb2, stringEq, arrayLength(fields));
  Type.updateRecordFieldsIndexMap(fields, indexMap);
end collectRecordFields;

function collectRecordField
  input InstNode component;
  input output list<Field> fields;
protected
  InstNode comp_node = InstNode.resolveInner(component);
  Component comp;
algorithm
  if InstNode.isProtected(comp_node) then
    fields := Field.LOCAL(InstNode.name(comp_node)) :: fields;
  else
    comp := InstNode.component(comp_node);

    if Component.isFinal(comp) then
      fields := Field.LOCAL(InstNode.name(comp_node)) :: fields;
    elseif not Component.isOutput(comp) then
      fields := Field.INPUT(InstNode.name(comp_node)) :: fields;
    end if;
  end if;
end collectRecordField;

function fieldsToDAE
  input list<Field> fields;
  output list<String> fieldNames = {};
algorithm
  for field in fields loop
    () := match field
      case Field.INPUT()
        algorithm
          fieldNames := field.name :: fieldNames;
        then
          ();

      else ();
    end match;
  end for;
end fieldsToDAE;

function foldInputFields<T, ArgT>
  input list<Field> fields;
  input list<T> args;
  input FuncT func;
  input output ArgT foldArg;

  partial function FuncT
    input T arg;
    input output ArgT foldArg;
  end FuncT;
protected
  T arg;
  list<T> rest_args = args;
algorithm
  for field in fields loop
    arg :: rest_args := rest_args;

    if Field.isInput(field) then
      foldArg := func(arg, foldArg);
    end if;
  end for;
end foldInputFields;

function toDeclarationStream
  input InstNode recordNode;
  input String indent;
  input output IOStream.IOStream s;
protected
  InstNode node;
algorithm
  node := getDeclarationNode(recordNode, evaluate = false);
  s := IOStream.append(s, indent);
  s := IOStream.append(s, InstNode.toString(node));
end toDeclarationStream;

function toFlatDeclarationStream
  input InstNode recordNode;
  input BaseModelica.OutputFormat format;
  input String indent;
  input output IOStream.IOStream s;
protected
  InstNode node;
algorithm
  node := getDeclarationNode(recordNode, evaluate = true);
  s := IOStream.append(s, InstNode.toFlatString(node, format, indent));
end toFlatDeclarationStream;

function getDeclarationNode
  input InstNode recordNode;
  input Boolean evaluate;
  output InstNode declNode;
protected
  InstNodeType node_ty;
algorithm
  node_ty := InstNode.nodeType(recordNode);
  declNode := instRecord(recordNode);
  Typing.typeClass(declNode, NFInstContext.RELAXED);
  // Keep the node type from the original node to get the correct name.
  declNode := InstNode.setNodeType(node_ty, declNode);

  if evaluate then
    EvalConstants.evaluateRecordDeclaration(declNode);
  end if;
end getDeclarationNode;

function collectExternalStructs
  "Checks that the records in ty can be passed to an external function in the
   given language, and adds their C structs, MLS 3.7, section 12.9.1.3."
  input Type ty;
  input String language;
  input SourceInfo info;
  input output list<DAE.ExternalStruct> structs;
protected
  Type ety = Type.arrayElementType(ty), cty;
  String name;
  DAE.ExternalStruct s;
  Absyn.Path path;
algorithm
  if not Type.isRecord(ety) then
    return;
  end if;

  name := Type.toString(ety);

  if language <> "C" then
    Error.addSourceMessage(Error.EXTERNAL_RECORD_LANGUAGE, {name, language}, info);
    fail();
  end if;

  s := externalStruct(Type.complexNode(ety));
  DAE.ExternalStruct.EXTERNAL_STRUCT(path = path) := s;

  if List.any(structs, function isExternalStructFor(path = path)) then
    return;
  end if;

  structs := s :: structs;

  for c in Type.complexComponents(ety) loop
    cty := InstNode.getType(c);

    if Type.isArray(cty) then
      Error.addSourceMessage(Error.EXTERNAL_RECORD_ARRAY_COMPONENT, {name, InstNode.name(c)}, info);
      fail();
    end if;

    structs := collectExternalStructs(cty, language, info, structs);
  end for;
end collectExternalStructs;

function externalStruct
  "The C struct of a record class: the CStructTag and CName annotations, or
   the names of the class and its components. A record with neither an
   Include nor a CStructTag annotation gets no tag, since MLS 3.6 and earlier
   let the external code define a struct with the name of the record."
  input InstNode recordNode;
  output DAE.ExternalStruct extStruct;
protected
  String tag, record_name;
  Option<String> name_ann;
  Boolean has_tag = false;
  Option<SCode.Annotation> ann, include_ann = NONE();
  list<tuple<String, String>> cnames = {};
algorithm
  tag := InstNode.name(recordNode);

  for cmt in InstNode.getComments(recordNode) loop
    ann := SCodeUtil.commentAnnotation(cmt);

    if isSome(ann) then
      if not has_tag then
        name_ann := annotationString(Util.getOption(ann), "CStructTag", InstNode.info(recordNode));

        if isSome(name_ann) then
          SOME(tag) := name_ann;
          has_tag := true;
        end if;
      end if;

      if isNone(include_ann) and
         not SCodeUtil.isEmptyMod(SCodeUtil.lookupAnnotation(Util.getOption(ann), "Include")) then
        include_ann := ann;
      end if;
    end if;
  end for;

  record_name := AbsynUtil.pathString(InstNode.fullPath(recordNode));

  if has_tag or isSome(include_ann) then
    checkCName(tag, record_name, "CStructTag", InstNode.info(recordNode));
  else
    tag := "";
  end if;

  for c in ClassTree.getComponents(Class.classTree(InstNode.getClass(recordNode))) loop
    ann := SCodeUtil.commentAnnotation(Component.comment(InstNode.component(c)));
    name_ann := if isSome(ann) then annotationString(Util.getOption(ann), "CName", InstNode.info(c)) else NONE();
    checkCName(Util.getOptionOrDefault(name_ann, InstNode.name(c)),
      record_name + "." + InstNode.name(c), "CName", InstNode.info(c));

    if isSome(name_ann) then
      cnames := (InstNode.name(c), Util.getOption(name_ann)) :: cnames;
    end if;
  end for;

  extStruct := DAE.ExternalStruct.EXTERNAL_STRUCT(InstNode.fullPath(recordNode), tag,
    listReverseInPlace(cnames), include_ann, InstNode.info(recordNode));
end externalStruct;

function warnUntaggedExternalStructs
  "MLS 3.7, section 12.9.1.3, deprecates a record without an Include
   annotation in an external call. A record with a CStructTag can use a struct
   that another record or the function defines, so only records with neither
   annotation are reported."
  input FunctionTree funcs;
protected
  UnorderedSet<String> warned;
  Sections sections;
algorithm
  if not Config.languageStandardAtLeast(Config.LanguageStandard._3_7) then
    return;
  end if;

  warned := UnorderedSet.new(stringHashDjb2, stringEq);

  for fn in FunctionTree.listValues(funcs) loop
    () := match Class.getSections(InstNode.getClass(Function.instance(fn)))
      case sections as Sections.EXTERNAL()
        algorithm
          for s in sections.structs loop
            warnUntaggedExternalStruct(s, warned);
          end for;
        then
          ();

      else ();
    end match;
  end for;
end warnUntaggedExternalStructs;

protected

function warnUntaggedExternalStruct
  input DAE.ExternalStruct extStruct;
  input UnorderedSet<String> warned;
protected
  String name;
algorithm
  () := match extStruct
    case DAE.ExternalStruct.EXTERNAL_STRUCT(tag = "")
      algorithm
        name := AbsynUtil.pathString(extStruct.path);

        if not UnorderedSet.contains(name, warned) then
          UnorderedSet.add(name, warned);
          Error.addSourceMessage(Error.EXTERNAL_RECORD_NO_INCLUDE, {name}, extStruct.info);
        end if;
      then
        ();

    else ();
  end match;
end warnUntaggedExternalStruct;

function isExternalStructFor
  input DAE.ExternalStruct extStruct;
  input Absyn.Path path;
  output Boolean res;
protected
  Absyn.Path struct_path;
algorithm
  DAE.ExternalStruct.EXTERNAL_STRUCT(path = struct_path) := extStruct;
  res := AbsynUtil.pathEqual(struct_path, path);
end isExternalStructFor;

function annotationString
  input SCode.Annotation ann;
  input String name;
  input SourceInfo info;
  output Option<String> str;
algorithm
  str := match SCodeUtil.lookupAnnotation(ann, name)
    local
      String value;

    case SCode.Mod.NOMOD() then NONE();
    case SCode.Mod.MOD(binding = SOME(Absyn.Exp.STRING(value = value))) then SOME(value);
    else
      algorithm
        Error.addSourceMessage(Error.ANNOTATION_NOT_STRING_LITERAL, {name}, info);
      then
        fail();
  end match;
end annotationString;

function checkCName
  input String cname;
  input String elementName;
  input String annotationName;
  input SourceInfo info;
algorithm
  if not Util.isCIdentifier(cname) or Util.isCKeyword(cname) then
    Error.addSourceMessage(Error.EXTERNAL_RECORD_C_NAME, {cname, elementName, annotationName}, info);
    fail();
  end if;
end checkCName;

annotation(__OpenModelica_Interface="nf_frontend");
end NFRecord;

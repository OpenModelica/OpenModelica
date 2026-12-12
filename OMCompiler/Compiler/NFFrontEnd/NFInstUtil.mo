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

encapsulated package NFInstUtil
  import Absyn;
  import Algorithm = NFAlgorithm;
  import Binding = NFBinding;
  import Call = NFCall;
  import Class = NFClass;
  import NFClassTree.ClassTree;
  import Component = NFComponent;
  import ComponentRef = NFComponentRef;
  import Equation = NFEquation;
  import Expression = NFExpression;
  import FlatModel = NFFlatModel;
  import NFFlatten.FunctionTree;
  import NFFunction.Function;
  import NFInstNode.InstNode;
  import NFPrefixes.{Variability, Purity};
  import SCode;
  import Statement = NFStatement;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Variable = NFVariable;

protected
  import AbsynUtil;
  import DAE;
  import BaseModelica;
  import SCodeUtil;
  import Dump;
  import ElementSource;
  import Flags;
  import UnorderedMap;
  import MetaModelica.Dangerous.listReverseInPlace;
  import SCodeDump;
  import ExecStat.execStat;
  import ErrorExt;
  import Inst = NFInst;
  import NFInstContext;
  import List;
  import Lookup = NFLookup;
  import Util;

public
  function dumpFlatModelDebug
    input String stage;
    input FlatModel flatModel;
    input FunctionTree functions = FunctionTree.new();
  protected
    FlatModel flat_model = flatModel;
  algorithm
    if Flags.getConfigString(Flags.OBFUSCATE) == "protected" or
       Flags.getConfigString(Flags.OBFUSCATE) == "encrypted" then
      flat_model := FlatModel.obfuscate(flat_model);
    end if;

    // --dumpFlatModel=stage dumps specific stages, --dumpFlatModel dumps all stages.
    if Flags.isConfigFlagSet(Flags.DUMP_FLAT_MODEL, stage) or
       listEmpty(Flags.getConfigStringList(Flags.DUMP_FLAT_MODEL)) then
      flat_model := combineSubscripts(flatModel);

      print("########################################\n");
      print(stage);
      print("\n########################################\n\n");

      if Flags.getConfigBool(Flags.BASE_MODELICA) then
        FlatModel.printFlatString(flat_model, functions);
      else
        FlatModel.printString(flat_model, functions);
      end if;

      print("\n");
    end if;
  end dumpFlatModelDebug;

  function combineSubscripts
    input output FlatModel flatModel;
  algorithm
    if Flags.isSet(Flags.COMBINE_SUBSCRIPTS) then
      flatModel := FlatModel.mapExp(flatModel, combineSubscriptsExp);
    end if;
  end combineSubscripts;

  function combineSubscriptsExp
    input output Expression exp;
  protected
    function traverser
      input output Expression exp;
    algorithm
      () := match exp
        case Expression.CREF()
          algorithm
            exp.cref := ComponentRef.combineSubscripts(exp.cref);
          then
            ();

        else ();
      end match;
    end traverser;
  algorithm
    exp := Expression.map(exp, traverser);
  end combineSubscriptsExp;

  function printStructuralParameters
    input FlatModel flatModel;
  protected
    list<Variable> params;
    list<String> names;
  algorithm
    if Flags.isSet(Flags.PRINT_STRUCTURAL) then
      params := list(v for v guard Variable.isStructural(v) in flatModel.variables);

      if not listEmpty(params) then
        names := list(ComponentRef.toString(v.name) for v in params);
        Error.addMessage(Error.NOTIFY_FRONTEND_STRUCTURAL_PARAMETERS,
          {stringDelimitList(names, ", ")});
      end if;
    end if;
  end printStructuralParameters;

  function dumpFlatModel
    input FlatModel flatModel;
    input FunctionTree functions;
    output String str;
  protected
    FlatModel flat_model;
  algorithm
    flat_model := combineSubscripts(flatModel);
    str := FlatModel.toFlatString(flat_model, functions);
  end dumpFlatModel;

  function replaceEmptyArrays
    input output FlatModel flatModel;
  algorithm
    flatModel := FlatModel.mapExp(flatModel, replaceEmptyArraysExp);
    flatModel.algorithms := list(removeEmptyArraysAlg(a) for a in flatModel.algorithms);
    flatModel.initialAlgorithms := list(removeEmptyArraysAlg(a) for a in flatModel.initialAlgorithms);
  end replaceEmptyArrays;

  function removeEmptyArraysAlg
    "Removes variables with 0-dimensions from the inputs and outputs of an algorithm."
    input output Algorithm alg;
  algorithm
    alg.inputs := list(c for c guard not ComponentRef.isEmptyArray(c) in alg.inputs);
    alg.outputs := list(c for c guard not ComponentRef.isEmptyArray(c) in alg.outputs);
  end removeEmptyArraysAlg;

  function replaceEmptyArraysExp
    "Variables with 0-dimensions are not present in the flat model, so replace
     any cref that refers to such a variable with an empty array expression."
    input output Expression exp;
  protected
    function traverser
      input Expression exp;
      output Expression outExp;
    protected
      ComponentRef cref;
      list<Subscript> subs;
      Type ty;
    algorithm
      outExp := match exp
        case Expression.CREF(cref = cref)
          guard ComponentRef.isEmptyArray(cref)
          algorithm
            if ComponentRef.hasSubscripts(cref) then
              cref := ComponentRef.fillSubscripts(cref);
              cref := ComponentRef.replaceWholeSubscripts(cref);
              subs := ComponentRef.subscriptsAllFlat(cref);
              cref := ComponentRef.stripSubscriptsAll(cref);
              ty := ComponentRef.getSubscriptedType(cref, includeScope = true);
            else
              subs := {};
              ty := exp.ty;
            end if;

            outExp := Expression.makeEmptyArray(ty);

            if not listEmpty(subs) then
              outExp := Expression.SUBSCRIPTED_EXP(outExp, subs, exp.ty, false);
            end if;
          then
            outExp;

        else exp;
      end match;
    end traverser;
  algorithm
    exp := Expression.map(exp, traverser);
  end replaceEmptyArraysExp;

  function expandSlicedCrefs
    input output FlatModel flatModel;
    input output FunctionTree functions;
  algorithm
    if Flags.isSet(Flags.COMBINE_SUBSCRIPTS) or not Flags.isSet(Flags.NF_SCALARIZE) then
      return;
    end if;

    flatModel.variables := list(Variable.mapExpShallow(v, expandSlicedCrefsExp) for v in flatModel.variables);
    flatModel := FlatModel.mapEquations(flatModel, expandSlicedCrefsEq);
    flatModel := FlatModel.mapAlgorithms(flatModel, expandSlicedCrefsAlg);
    functions := FunctionTree.map(functions, expandSlicedCrefsFunction);
  end expandSlicedCrefs;

  function addTrailingWholeIndices
    "Add implicit trailing subscripts to array expressions.
    E.g. for Real[10,2] a this will replace a[i] with a[i,:]."
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.CREF()
        guard ComponentRef.hasImplicitTrailingIndex(exp.cref)
        algorithm
          exp.cref := ComponentRef.fillSubscripts(exp.cref);
        then exp;

      else exp;
    end match;
  end addTrailingWholeIndices;

  function expandSlicedCrefsExp
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.CREF()
        guard ComponentRef.isSliced(exp.cref)
        then expandSlicedCrefsExp2(exp.cref, exp.ty);

      else exp;
    end match;
  end expandSlicedCrefsExp;

  function expandSlicedCrefsExp2
    input ComponentRef cref;
    input Type ty;
    output Expression outExp;
  protected
    ComponentRef cr;
    list<tuple<InstNode, Expression>> iterators;
  algorithm
    (cr, iterators) := ComponentRef.iterate(cref);
    outExp := Expression.CALL(
      Call.TYPED_ARRAY_CONSTRUCTOR(
        ty,
        ComponentRef.variability(cref),
        ComponentRef.purity(cref),
        Expression.fromCref(cr),
        iterators
      )
    );
  end expandSlicedCrefsExp2;

  function expandSlicedCrefsEq
    input output Equation eq;
  protected
    Expression e1, e2;
    Equation eq2;
  algorithm
    eq := match eq
      case Equation.EQUALITY(rhs = e1)
        algorithm
          e2 := Expression.map(e1, addTrailingWholeIndices);
          e2 := Expression.map(e2, expandSlicedCrefsExp);

          if not referenceEq(e1, e2) then
            eq.rhs := e2;
          end if;
        then
          eq;

      else
        algorithm
          eq2 := Equation.mapExpShallow(eq, function Expression.map(func = addTrailingWholeIndices));
        then Equation.mapExpShallow(eq2, function Expression.map(func = expandSlicedCrefsExp));
    end match;
  end expandSlicedCrefsEq;

  function expandSlicedCrefsAlg
    input output Algorithm alg;
  algorithm
    alg.statements := list(Statement.map(s, expandSlicedCrefsStmt) for s in alg.statements);
  end expandSlicedCrefsAlg;

  function expandSlicedCrefsStmt
    input output Statement stmt;
  protected
    Expression e1, e2;
  algorithm
    stmt := match stmt
      local
        Statement stmt2;
      case Statement.ASSIGNMENT(rhs = e1)
        algorithm
          stmt.lhs := Expression.map(stmt.lhs, addTrailingWholeIndices);
          e2 := Expression.map(e1, addTrailingWholeIndices);
          e2 := Expression.map(e2, expandSlicedCrefsExp);

          if not referenceEq(e1, e2) then
            stmt.rhs := e2;
          end if;
        then
          stmt;

      else
        algorithm
          stmt2 := Statement.mapExpShallow(stmt, function Expression.map(func = addTrailingWholeIndices));
        then Statement.mapExpShallow(stmt2, function Expression.map(func = expandSlicedCrefsExp));
    end match;
  end expandSlicedCrefsStmt;

  function expandSlicedCrefsFunction
    input Absyn.Path fnPath;
    input output Function fn;
  algorithm
    fn := Function.mapExp(fn,
      function Expression.map(func = expandSlicedCrefsExp), mapBody = false);
    fn := Function.mapBody(fn, expandSlicedCrefsAlg);
  end expandSlicedCrefsFunction;

  type MergeNameMap = UnorderedMap<String, Absyn.ComponentRef>;
  type MergedBinding = tuple<Absyn.Exp, SCode.Each>;

  function makeMergeNameMap
    output MergeNameMap nameMap = UnorderedMap.new<Absyn.ComponentRef>(stringHashDjb2, stringEq);
  end makeMergeNameMap;

  function mergeScalars
    "Tries to merge components inside the given class into arrays. Components
     can be merged if they have e.g. the same type, same prefixes, same
     modifiers, etc."
    input output InstNode node;
    input Absyn.Path classPath;
    input Boolean isRootClass;
    input MergeNameMap nameMap = makeMergeNameMap();
  protected
    SCode.Element elem;
  algorithm
    if not Flags.isSet(Flags.MERGE_COMPONENTS) then
      return;
    end if;

    elem := InstNode.definition(node);
    elem := mergeScalars2(elem, node, classPath, isRootClass, nameMap);
    node := InstNode.setDefinition(elem, node);
    execStat(getInstanceName());
  end mergeScalars;

  function mergeScalars2
    "Helper function to mergeScalars, does the actual merging."
    input output SCode.Element cls;
    input InstNode scope;
    input Absyn.Path classPath;
    input Boolean isRootClass;
    input MergeNameMap nameMap;
  protected
    SCode.ClassDef cdef;
    list<SCode.Element> elems;
  algorithm
    () := match cls
      case SCode.Element.CLASS(classDef = cdef as SCode.ClassDef.PARTS())
        algorithm
          // Merge components.
          elems := mergeScalars3(cdef.elementLst, scope, nameMap);
          elems := list(mergeScalarsElement(e, nameMap) for e in elems);
          cdef.elementLst := elems;
          // Replace references to merged components with their new names.
          cdef.normalEquationLst := mergeScalarsEql(cdef.normalEquationLst, nameMap);
          cdef.initialEquationLst := mergeScalarsEql(cdef.initialEquationLst, nameMap);
          cdef.normalAlgorithmLst := mergeScalarsAlgs(cdef.normalAlgorithmLst, nameMap);
          cdef.initialAlgorithmLst := mergeScalarsAlgs(cdef.initialAlgorithmLst, nameMap);
          cls.classDef := cdef;

          if isRootClass then
            System.writeFile(AbsynUtil.pathString(classPath) + "_merged_table.json",
              UnorderedMap.toJSON(nameMap, Util.id, Dump.printComponentRefStr));
          end if;
        then
          ();

      else ();
    end match;
  end mergeScalars2;

  function mergeScalars3
    "Helper function to mergeScalars2. Takes a list of elements and returns a
     new list with components merged, as well as a map of the merged components'
     old names to their new names."
    input list<SCode.Element> elements;
    input InstNode scope;
    input MergeNameMap nameMap;
    output list<SCode.Element> outElements;
  protected
    list<list<SCode.Element>> mergeable;
    SCode.Element merged_e;
    Integer i = UnorderedMap.size(nameMap) + 1;
    String prefix;
  algorithm
    // Find the groups of mergeable component.
    (mergeable, outElements) := makeMergeMap(elements);

    // Merge each group of mergeable components.
    for el in mergeable loop
      // The name of the merged component will be $LastIdentInTypeOfComponent +
      // an index to ensure the name is unique.
      prefix := "$" + AbsynUtil.pathLastIdent(SCodeUtil.getElementTypePath(listHead(el)));

      ErrorExt.setCheckpoint(getInstanceName());
      try
        merged_e := mergeComponents(el, prefix + String(i), scope, nameMap);
        ErrorExt.delCheckpoint(getInstanceName());
        i := i + 1;
        outElements := merged_e :: outElements;
      else
        ErrorExt.rollBack(getInstanceName());
        for e in el loop
          outElements := e :: outElements;
        end for;
      end try;
    end for;

    outElements := listReverseInPlace(outElements);
  end mergeScalars3;

  function makeMergeMap
    "Takes a list of elements and returns a list of mergeable component groups
     and a list of all other unmergeable elements."
    input list<SCode.Element> elements;
    output list<list<SCode.Element>> mergeable = {};
    output list<SCode.Element> unmergeable = {};
  protected
    type ElementList = list<SCode.Element>;
    UnorderedMap<String, ElementList> merge_map;
    list<list<SCode.Element>> grouped_elems;

    function append_merge
      input Option<list<SCode.Element>> oldValue;
      input SCode.Element elem;
      output list<SCode.Element> newValue;
    algorithm
      if isSome(oldValue) then
        SOME(newValue) := oldValue;
      else
        newValue := {};
      end if;

      newValue := elem :: newValue;
    end append_merge;
  algorithm
    merge_map := UnorderedMap.new<ElementList>(stringHashDjb2, stringEq);

    // Group the components by their signature if they fulfill the requirements
    // for being considered mergeable.
    for e in elements loop
      () := match e
        case SCode.Element.COMPONENT()
          guard isMergeableComponent(e)
          algorithm
            // Canonicalize the mod so we don't have to deal with submodifiers
            // that modify the same element.
            e.modifications := canonicalizeMod(e.modifications);
            UnorderedMap.addUpdate(getComponentSignature(e),
              function append_merge(elem = e), merge_map);
          then
            ();

        else
          algorithm
            unmergeable := e :: unmergeable;
          then
            ();
      end match;
    end for;

    grouped_elems := UnorderedMap.valueList(merge_map);

    // Move single mergeable components to the list of unmergeables.
    for el in grouped_elems loop
      if listLength(el) == 1 then
        unmergeable := listHead(el) :: unmergeable;
      else
        mergeable := listReverseInPlace(el) :: mergeable;
      end if;
    end for;
  end makeMergeMap;

  function canonicalizeMod
    "Merges submodifiers in the modifier, (a(x = 1), a(y = 2)) => (a(x = 1, y = 2))"
    input output SCode.Mod mod;
  protected
    UnorderedMap<String, SCode.SubMod> sub_mods;

    function merge_mod
      input SCode.SubMod subMod1;
      input SCode.SubMod subMod2;
      output SCode.SubMod subMod;
    protected
      SCode.Mod mod1, mod2;
    algorithm
      mod1 := subMod1.mod;
      mod2 := subMod2.mod;

      mod1 := match (mod1, mod2)
        case (SCode.Mod.MOD(), SCode.Mod.MOD())
          guard isNone(mod1.binding) or isNone(mod2.binding)
          algorithm
            mod1.binding := if isSome(mod1.binding) then mod1.binding else mod2.binding;
            mod1.subModLst := listAppend(mod1.subModLst, mod2.subModLst);
          then
            mod1;

        else
          algorithm
            Error.addMultiSourceMessage(Error.DUPLICATE_MODIFICATIONS,
              {subMod1.ident, ""}, {SCodeUtil.getModifierInfo(mod1), SCodeUtil.getModifierInfo(mod2)});
          then
            fail();
      end match;

      subMod := SCode.SubMod.NAMEMOD(subMod1.ident, mod1);
    end merge_mod;
  algorithm
    () := match mod
      case SCode.MOD()
        guard not listEmpty(mod.subModLst)
        algorithm
          sub_mods := UnorderedMap.new<SCode.SubMod>(stringHashDjb2, stringEq);

          for sm in mod.subModLst loop
            UnorderedMap.addMerge(sm.ident, sm, merge_mod, sub_mods);
          end for;

          mod.subModLst := list(canonicalizeSubMod(sm) for sm in UnorderedMap.valueList(sub_mods));
        then
          ();

      else ();
    end match;
  end canonicalizeMod;

  function canonicalizeSubMod
    input output SCode.SubMod subMod;
  algorithm
    subMod.mod := canonicalizeMod(subMod.mod);
  end canonicalizeSubMod;

  function isMergeableComponent
    "Returns true if an element is a component that is considered to be
     mergeable, otherwise false. A component is considered to be not mergeable
     if it is e.g. a redeclare or inner/outer."
    input SCode.Element element;
    output Boolean isMergeable;
  algorithm
    isMergeable := match element
      case SCode.Element.COMPONENT(attributes = SCode.Attributes.ATTR(arrayDims = {}),
                                   prefixes = SCode.Prefixes.PREFIXES(
                                     redeclarePrefix = SCode.Redeclare.NOT_REDECLARE(),
                                     innerOuter = Absyn.InnerOuter.NOT_INNER_OUTER(),
                                     replaceablePrefix = SCode.Replaceable.NOT_REPLACEABLE()),
                                   condition = NONE())
        then isMergeableType(element.typeSpec) and isMergeableMod(element.modifications);

      else false;
    end match;
  end isMergeableComponent;

  function isMergeableMod
    input SCode.Mod mod;
    output Boolean mergeable;
  algorithm
    mergeable := match mod
      // each is only supported for bindings, see mergeBinding
      case SCode.MOD(eachPrefix = SCode.Each.EACH())
        then isSome(mod.binding) and listEmpty(mod.subModLst);

      case SCode.MOD()
        algorithm
          for m in mod.subModLst loop
            if not isMergeableMod(m.mod) then
              mergeable := false;
              return;
            end if;
          end for;
        then
          true;

      case SCode.NOMOD() then true;
      case SCode.REDECL() then true;
      else false;
    end match;
  end isMergeableMod;

  function isMergeableType
    input Absyn.TypeSpec ty;
    output Boolean mergeable;
  algorithm
    mergeable := match ty
      case Absyn.TPATH(arrayDim = NONE()) then true;
      else false;
    end match;
  end isMergeableType;

  function getComponentSignature
    "Creates a signature string for a component which consists of the components
     attributes, type, and modifiers, that can be used to group similar
     components together."
    input SCode.Element element;
    output String signature;
  protected
    SCode.Prefixes prefs;
    SCode.Attributes attrs;
    Absyn.TypeSpec ty;
    SCode.Mod mod;
  algorithm
    SCode.Element.COMPONENT(prefixes = prefs, attributes = attrs, typeSpec = ty,
      modifications = mod) := element;

    signature := stringAppendList({
      SCodeDump.visibilityStr(prefs.visibility),
      SCodeDump.finalStr(prefs.finalPrefix),
      SCodeDump.connectorTypeStr(attrs.connectorType),
      SCodeDump.variabilityString(attrs.variability),
      Dump.unparseDirectionSymbolStr(attrs.direction),
      Dump.unparseTypeSpec(ty),
      getModSignature(mod)
    });
  end getComponentSignature;

  function getModSignature
    "Creates a signature string for a modifier that can be hashed in order to
     group similar modifiers. The signature is similar to the string
     representation of the modifier with the binding expressions removed, e.g.:

       (x=3, y(start=1)=4, m(a=1)) => '(m(a=,),x=,y(start=,)=,)'

     Submodifiers are also sorted by their names, so (x=3, y=4) and (y=4, x=3)
     both have the signature '(x=,y=,)'."
    input SCode.Mod mod;
    input String name = "";
    output String signature;
  protected
    function sub_mod_lt
      input SCode.SubMod m1;
      input SCode.SubMod m2;
      output Boolean res = m1.ident < m2.ident;
    end sub_mod_lt;

    list<String> strl = {};
    Boolean has_binding, has_submods;
  algorithm
    signature := match mod
      case SCode.Mod.MOD()
        algorithm
          has_binding := isSome(mod.binding);
          has_submods := not listEmpty(mod.subModLst);

          if has_binding then
            strl := "=" :: strl;
          end if;

          if has_submods then
            strl := ")" :: strl;

            for m in List.sort(mod.subModLst, sub_mod_lt) loop
              strl := "," :: strl;
              strl := getModSignature(m.mod, m.ident) :: strl;
            end for;

            strl := "(" :: strl;
          end if;

          if has_binding or has_submods then
            strl := name :: strl;
          end if;

          if SCodeUtil.finalBool(mod.finalPrefix) then
            strl := "final " :: strl;
          end if;

          if SCodeUtil.eachBool(mod.eachPrefix) then
            strl := "each " :: strl;
          end if;
        then
          stringAppendList(strl);

      // only identical redeclarations can be merged
      case SCode.Mod.REDECL()
        then "redeclare " + SCodeDump.unparseElementStr(mod.element);

      else "";
    end match;
  end getModSignature;

  function mergeComponents
    "Merges a list of components into a single component."
    input list<SCode.Element> components;
    input String prefix;
    input InstNode scope;
    input MergeNameMap nameMap;
    output SCode.Element mergedComponent;
  protected
    Absyn.TypeSpec ty;
    SCode.Prefixes prefs;
    SCode.Attributes attrs;
    SCode.Mod mod;
    Integer i = 1;
    String name;
    Absyn.ComponentRef cref;
    list<SCode.Mod> mods;
  algorithm
    // All components should have the same type and attributes, so take them
    // from the first component in the list.
    SCode.Element.COMPONENT(typeSpec = ty,
                            prefixes = prefs,
                            attributes = attrs) := listHead(components);

    // Add a dimension equal to the number of components.
    attrs.arrayDims := {AbsynUtil.makeIntegerSubscript(listLength(components))};

    // Merge the modifiers into a single modifier.
    mods := list(SCodeUtil.componentMod(c) for c in components);
    mod := mergeMods(mods, ty, prefix, scope, SCodeUtil.elementInfo(listHead(components)));

    mergedComponent := SCode.Element.COMPONENT(
      prefix,
      prefs,
      attrs,
      ty,
      mod,
      SCode.noComment,
      NONE(),
      Absyn.dummyInfo
    );

    // Add a mapping from old name to new name for each of the merged components.
    for c in components loop
      SCode.Element.COMPONENT(name = name) := c;
      cref := Absyn.ComponentRef.CREF_IDENT(prefix, {AbsynUtil.makeIntegerSubscript(i)});
      i := i + 1;
      UnorderedMap.addUnique(name, cref, nameMap);
    end for;
  end mergeComponents;

  function mergeMods
    "Merges a list of modifiers into one modifier. All modifiers are assumed to
     be equal with exception for binding expressions."
    input list<SCode.Mod> mods;
    input Absyn.TypeSpec ty "The type of the merged components.";
    input String mergedName;
    input InstNode scope;
    input SourceInfo info;
    output SCode.Mod mod;
  protected
    list<Absyn.Path> names;
    list<list<Absyn.Exp>> bindings;
    list<Absyn.Exp> b;
    UnorderedMap<Absyn.Path, MergedBinding> binding_map;
  algorithm
    if listEmpty(mods) then
      mod := SCode.Mod.NOMOD();
      return;
    end if;

    // Get the paths of all the modified elements.
    mod := listHead(mods);
    names := getModNames(mod);
    bindings := List.fill({}, listLength(names));

    // Collect the bindings from all modifiers.
    for m in listReverse(mods) loop
      bindings := getModBindings(m, names, bindings);
    end for;

    // Make a name => binding map.
    binding_map := UnorderedMap.new<MergedBinding>(AbsynUtil.pathHash, AbsynUtil.pathEqual);
    bindings := listReverse(bindings);
    for name in names loop
      b :: bindings := bindings;
      UnorderedMap.add(name, mergeBinding(b, name, lookupMod(name, mod), ty, mergedName, scope, info), binding_map);
    end for;

    // Use one the modifiers as a template and replace the bindings in it with
    // the merged bindings, in order to preserve 'each' and 'final'.
    mod := mergeMods2(mod, binding_map);
  end mergeMods;

  function mergeBinding
    "Merges the bindings of one modified element into an array. Equal bindings
     of a direct element of the merged components get each instead, which
     keeps e.g. their sizes equal. A binding with each stays as it is if all
     bindings are equal, otherwise each binding is filled over the dimensions
     of the elements the each applies to."
    input list<Absyn.Exp> bindings;
    input Absyn.Path name;
    input SCode.Mod mod;
    input Absyn.TypeSpec ty;
    input String mergedName;
    input InstNode scope;
    input SourceInfo info;
    output MergedBinding binding;
  protected
    String cref_name;
    Absyn.ComponentRef cref;
    Integer dim_count;
  algorithm
    binding := match mod
      case SCode.MOD()
        guard (isDirectElement(name) or SCodeUtil.eachBool(mod.eachPrefix)) and
              List.allEqual(bindings, AbsynUtil.expEqual)
        then (listHead(bindings), SCode.Each.EACH());

      case SCode.MOD(eachPrefix = SCode.Each.EACH())
        algorithm
          // Only q(each start = s) is supported, i.e. the each applies to the
          // dimensions of q which is a direct element of the merged components.
          Absyn.Path.QUALIFIED(name = cref_name, path = Absyn.Path.IDENT()) := name;
          cref := Absyn.ComponentRef.CREF_QUAL(mergedName, {}, Absyn.ComponentRef.CREF_IDENT(cref_name, {}));
          dim_count := elementDimCount(ty, cref_name, scope, info);
        then
          (Absyn.Exp.ARRAY(if dim_count == 0 then bindings else
             list(AbsynUtil.makeFillCall(e, cref, 2, dim_count + 1) for e in bindings)), SCode.Each.NOT_EACH());

      else (Absyn.Exp.ARRAY(bindings), SCode.Each.NOT_EACH());
    end match;
  end mergeBinding;

  function isDirectElement
    "true for a path that names an element of the merged components, false
     for nested elements and the binding of the components themselves."
    input Absyn.Path name;
    output Boolean b;
  algorithm
    b := match name
      case Absyn.Path.IDENT() then name.name <> "$";
      else false;
    end match;
  end isDirectElement;

  function elementDimCount
    "Returns the number of dimensions of the element with the given name in
     the class given by the type, including the dimensions of its type."
    input Absyn.TypeSpec ty;
    input String name;
    input InstNode scope;
    input SourceInfo info;
    output Integer count;
  protected
    Absyn.Path path;
    InstNode cls, comp_scope;
    list<Absyn.Subscript> dims;
    Option<Absyn.ArrayDim> ty_dims;
  algorithm
    Absyn.TPATH(path = path) := ty;
    cls := Lookup.lookupClassName(path, scope, NFInstContext.NO_CONTEXT, info);
    cls := Inst.expand(cls, NFInstContext.NO_CONTEXT);
    (SCode.COMPONENT(attributes = SCode.ATTR(arrayDims = dims),
      typeSpec = Absyn.TPATH(path = path, arrayDim = ty_dims)), comp_scope) := componentDefinition(name, cls);
    cls := Lookup.lookupClassName(path, comp_scope, NFInstContext.NO_CONTEXT, info);
    cls := Inst.expand(cls, NFInstContext.NO_CONTEXT);
    count := listLength(dims) + listLength(Util.getOptionOrDefault(ty_dims, {})) + classDimCount(cls);
  end elementDimCount;

  function componentDefinition
    "Returns the definition of a local or inherited component in an expanded
     class, and the class that declares it."
    input String name;
    input InstNode clsNode;
    output SCode.Element definition;
    output InstNode scope = clsNode;
  protected
    array<InstNode> comps, exts;
  algorithm
    ClassTree.EXPANDED_TREE(components = comps, exts = exts) := Class.classTree(InstNode.getClass(clsNode));

    for c in comps loop
      if InstNode.isComponent(c) and InstNode.name(c) == name then
        definition := InstNode.definition(c);
        return;
      end if;
    end for;

    for e in exts loop
      try
        (definition, scope) := componentDefinition(name, e);
        return;
      else
      end try;
    end for;

    fail();
  end componentDefinition;

  function classDimCount
    "Returns the number of dimensions of an expanded class, e.g. 3 for
     type T = Real[2, 2] and type T2 = T[3]."
    input InstNode node;
    output Integer count;
  protected
    Class cls = InstNode.getClass(node);
  algorithm
    count := Class.dimensionCount(cls);
    count := match cls
      case Class.EXPANDED_DERIVED() then count + classDimCount(cls.baseClass);
      else count;
    end match;
  end classDimCount;

  function getModNames
    "Returns a list of the modified names in a modifier, e.g.:
       (x = 4, y(start = 1) = 3, m(a = 2)) => {x, y, y.start, m.a}"
    input SCode.Mod mod;
    input list<String> name = {};
    input output list<Absyn.Path> names = {};
  algorithm
    names := match mod
      case SCode.Mod.MOD()
        algorithm
          if isSome(mod.binding) then
            names := makeModPath(name) :: names;
          end if;

          for m in mod.subModLst loop
            names := getModNames(m.mod, m.ident :: name, names);
          end for;
        then
          names;

      else names;
    end match;
  end getModNames;

  function makeModPath
    input list<String> name;
    output Absyn.Path path;
  algorithm
    if listEmpty(name) then
      // Use $ to indicate an empty path since paths can't be empty.
      path := Absyn.Path.IDENT("$");
    else
      path := AbsynUtil.stringListPathReversed(name);
    end if;
  end makeModPath;

  function mergeMods2
    "Helper function to mergeMods, replaces bindings in the given modifier with
     the merged bindings."
    input output SCode.Mod mod;
    input UnorderedMap<Absyn.Path, MergedBinding> bindingMap;
    input list<String> name = {};
  protected
    Absyn.Exp new_binding;
    SCode.Each each_prefix;
    list<SCode.SubMod> submods = {};
  algorithm
    () := match mod
      case SCode.Mod.MOD()
        algorithm
          // If the modifier has a binding expression, look up the new binding
          // in the map and replace it.
          if isSome(mod.binding) then
            (new_binding, each_prefix) := UnorderedMap.getOrFail(makeModPath(name), bindingMap);
            mod.binding := SOME(new_binding);
            mod.eachPrefix := each_prefix;
          end if;

          // Recursively do the same to the submodifiers.
          if not listEmpty(mod.subModLst) then
            for m in mod.subModLst loop
              m.mod := mergeMods2(m.mod, bindingMap, m.ident :: name);
              submods := m :: submods;
            end for;

            mod.subModLst := listReverseInPlace(submods);
          end if;
        then
          ();

      else ();
    end match;
  end mergeMods2;

  function getModBindings
    "Looks up the named bindings in a modifier and appends them to the binding
     expression lists."
    input SCode.Mod mod;
    input list<Absyn.Path> names;
    input output list<list<Absyn.Exp>> bindings;
  protected
    list<Absyn.Exp> mod_bindings = {};
  algorithm
    for name in names loop
      mod_bindings := lookupModBinding(name, mod) :: mod_bindings;
    end for;

    bindings := list(cons(e1, e2) threaded for e1 in mod_bindings, e2 in bindings);
  end getModBindings;

  function lookupModBinding
    "Looks up the binding expression for the modifier given by the path."
    input Absyn.Path name;
    input SCode.Mod mod;
    output Absyn.Exp binding;
  algorithm
    SCode.Mod.MOD(binding = SOME(binding)) := lookupMod(name, mod);
  end lookupModBinding;

  function lookupMod
    "Looks up the modifier given by the path."
    input Absyn.Path name;
    input SCode.Mod mod;
    output SCode.Mod outMod;
  algorithm
    outMod := match name
      case Absyn.Path.IDENT()
        // $ means an empty path, return the given modifier in that case.
        // Otherwise look the name up in the modifier.
        then if name.name == "$" then mod else SCodeUtil.lookupModInMod(name.name, mod);

      case Absyn.Path.QUALIFIED()
        algorithm
          outMod := SCodeUtil.lookupModInMod(name.name, mod);
        then
          lookupMod(name.path, outMod);
    end match;
  end lookupMod;

  function mergeScalarsElement
    input output SCode.Element element;
    input MergeNameMap nameMap;
  algorithm
    () := match element
      case SCode.Element.EXTENDS()
        algorithm
          element.modifications := mergeScalarsMod(element.modifications, nameMap);
        then
          ();

      case SCode.Element.COMPONENT()
        algorithm
          element.modifications := mergeScalarsMod(element.modifications, nameMap);
        then
          ();

      else ();
    end match;
  end mergeScalarsElement;

  function mergeScalarsEql
    "Updates the names of merged components in a list of equations."
    input output list<SCode.Equation> eql;
    input MergeNameMap nameMap;
  algorithm
    eql := SCodeUtil.mapEquationsList(eql, function mergeScalarsEq(nameMap = nameMap));
  end mergeScalarsEql;

  function mergeScalarsEq
    "Updates the names of merged components in an equation."
    input output SCode.Equation eq;
    input MergeNameMap nameMap;
  algorithm
    eq := SCodeUtil.mapEquationExps(eq, function mergeScalarsExps(nameMap = nameMap));

    () := match eq
      case SCode.Equation.EQ_CONNECT()
        algorithm
          eq.crefLeft := mergeScalarsCref(eq.crefLeft, nameMap);
          eq.crefRight := mergeScalarsCref(eq.crefRight, nameMap);
        then
          ();

      else ();
    end match;
  end mergeScalarsEq;

  function mergeScalarsMod
    input output SCode.Mod mod;
    input MergeNameMap nameMap;
  algorithm
    () := match mod
      case SCode.Mod.MOD()
        algorithm
          mod.binding := Util.applyOption(mod.binding, function mergeScalarsExps(nameMap = nameMap));
          mod.subModLst := list(mergeScalarsSubMod(m, nameMap) for m in mod.subModLst);
        then
          ();

      else ();
    end match;
  end mergeScalarsMod;

  function mergeScalarsSubMod
    input output SCode.SubMod mod;
    input MergeNameMap nameMap;
  algorithm
    mod.mod := mergeScalarsMod(mod.mod, nameMap);
  end mergeScalarsSubMod;

  function mergeScalarsExps
    "Updates the names of merged components in an expression."
    input output Absyn.Exp exp;
    input MergeNameMap nameMap;
  algorithm
    exp := AbsynUtil.traverseExp(exp, mergeScalarsExp, nameMap);
  end mergeScalarsExps;

  function mergeScalarsExp
    input output Absyn.Exp exp;
    input output MergeNameMap nameMap;
  algorithm
    () := match exp
      case Absyn.Exp.CREF()
        guard not AbsynUtil.crefIsWild(exp.componentRef)
        algorithm
          exp.componentRef := mergeScalarsCref(exp.componentRef, nameMap);
        then
          ();

      else ();
    end match;
  end mergeScalarsExp;

  function mergeScalarsCref
    "Updates the names of a component reference if it refers to a merged component."
    input output Absyn.ComponentRef cref;
    input MergeNameMap nameMap;
  protected
    Option<Absyn.ComponentRef> repl_ocr;
    Absyn.ComponentRef repl_cr;
    list<Absyn.Subscript> subs;
  algorithm
    // Look up the first part of the cref in the name map.
    repl_ocr := UnorderedMap.get(AbsynUtil.crefFirstIdent(cref), nameMap);

    // If a replacement was found...
    if isSome(repl_ocr) then
      SOME(repl_cr) := repl_ocr;
      // The new name has a subscript that needs to be merged with any existing subscripts.
      subs := AbsynUtil.crefFirstSubs(cref);

      if not listEmpty(subs) then
        subs := listAppend(AbsynUtil.crefFirstSubs(repl_cr), subs);
        repl_cr := AbsynUtil.crefSetLastSubs(repl_cr, subs);
      end if;

      // Replace the first part of the cref with the new part.
      cref := AbsynUtil.crefReplaceFirst(cref, repl_cr);
    end if;
  end mergeScalarsCref;

  function mergeScalarsAlgs
    "Updates the names of merged components in a list of algorithm sections."
    input output list<SCode.AlgorithmSection> algs;
    input MergeNameMap nameMap;
  algorithm
    algs := list(SCodeUtil.mapAlgorithmStatements(a,
      function mergeScalarsStmt(nameMap = nameMap)) for a in algs);
  end mergeScalarsAlgs;

  function mergeScalarsStmt
    "Updates the names of merged components in a statement."
    input output SCode.Statement stmt;
    input MergeNameMap nameMap;
  algorithm
    stmt := SCodeUtil.mapStatementExps(stmt, function mergeScalarsExps(nameMap = nameMap));
  end mergeScalarsStmt;

  function mergeScalarsComponentBindings
    input InstNode node;
    input MergeNameMap nameMap;
  protected
    Class cls;
    ClassTree cls_tree;
  algorithm
    cls := InstNode.getClass(node);
    cls_tree := Class.classTree(cls);
    ClassTree.applyComponents(cls_tree, function mergeScalarsComponentBinding(nameMap = nameMap));
    cls := Class.setClassTree(cls_tree, cls);
    InstNode.updateClass(cls, node);
  end mergeScalarsComponentBindings;

  function mergeScalarsComponentBinding
    input InstNode node;
    input MergeNameMap nameMap;
  protected
    Component comp;
  algorithm
    if not InstNode.isComponent(node) then
      return;
    end if;

    comp := InstNode.component(node);

    () := match comp
      case Component.COMPONENT_DEF()
        algorithm
          comp.definition := mergeScalarsElement(comp.definition, nameMap);
          InstNode.updateComponent(comp, node);
        then
          ();

      else ();
    end match;
  end mergeScalarsComponentBinding;

  function createExtractorModel
    input FlatModel flatModel;
    input FunctionTree funcs;
    output FlatModel extractorModel = flatModel;
    output FunctionTree outFuncs = funcs;
  protected
    list<Variable> top_level_connectors, flows, inputs;
    Function fn_template;
    Integer index = 0;
    list<Equation> eqs = {};
    Equation eq;
    list<Expression> args;
  algorithm
    (top_level_connectors, flows, inputs) := collectExtractorModelVariables(flatModel.variables);
    fn_template := createExtractorModelDummyFn(top_level_connectors);
    args := list(Expression.fromCref(Variable.name(c)) for c in top_level_connectors);

    for f in flows loop
      (eq, outFuncs, index) := createExtractorModelDummyEq(f, "flow", fn_template, args, outFuncs, index);
      eqs := eq :: eqs;
    end for;

    for i in inputs loop
      (eq, outFuncs, index) := createExtractorModelDummyEq(i, "input", fn_template, args, outFuncs, index);
      eqs := eq :: eqs;
    end for;

    eqs := listReverseInPlace(eqs);
    extractorModel.equations := listAppend(extractorModel.equations, eqs);
  end createExtractorModel;

  function collectExtractorModelVariables
    input list<Variable> vars;
    output list<Variable> topLevelConnectorVars = {};
    output list<Variable> flowVars = {};
    output list<Variable> inputVars = {};
  protected
    InstNode top_node;
  algorithm
    for var in listReverse(vars) loop
      if not ComponentRef.isSimple(var.name) then
        top_node := ComponentRef.node(ComponentRef.last(var.name));

        if InstNode.isConnector(top_node) and InstNode.isPublic(top_node) then
          topLevelConnectorVars := var :: topLevelConnectorVars;

          if Variable.isFlow(var) then
            flowVars := var :: flowVars;
          elseif Variable.isInput(var) then
            inputVars := var :: flowVars;
          end if;
        end if;
      end if;
    end for;
  end collectExtractorModelVariables;

  constant Absyn.TypeSpec REAL_TYPE_SPEC = Absyn.TypeSpec.TPATH(Absyn.Path.IDENT("Real"), NONE());

  function createExtractorModelDummyFn
    input list<Variable> connectors;
    output Function fn;
  protected
    SCode.ClassDef cdef;
    SCode.Element output_param, elem;
    InstNode fn_node;
    list<SCode.Element> params;
    SCode.Mod output_binding;
    SCode.Comment cmt;
  algorithm
    output_binding := SCodeUtil.makeMod(binding = SOME(Absyn.Exp.INTEGER(0)));
    output_param := SCode.Element.COMPONENT("dummy", SCode.defaultPrefixes, SCode.defaultOutputAttr,
      REAL_TYPE_SPEC, output_binding, SCode.noComment, NONE(), Absyn.dummyInfo);
    params := listAppend(list(createExtractorModelDummyFnInput(c) for c in connectors), {output_param});

    cdef := SCode.ClassDef.PARTS(
      params,
      {},
      {},
      {},
      {},
      {},
      {},
      NONE()
    );

    cmt := SCode.COMMENT(SOME(SCode.Annotation.ANNOTATION(SCodeUtil.makeMod(subMods =
      {SCode.SubMod.NAMEMOD("Inline", SCodeUtil.makeMod(binding = SOME(Absyn.Exp.BOOL(false))))}))), NONE());

    elem := SCode.Element.CLASS(
      "dummy",
      SCode.defaultPrefixes,
      SCode.Encapsulated.NOT_ENCAPSULATED(),
      SCode.Partial.NOT_PARTIAL(),
      SCode.Restriction.R_FUNCTION(SCode.FunctionRestriction.FR_NORMAL_FUNCTION(Absyn.FunctionPurity.PURE())),
      cdef,
      cmt,
      Absyn.dummyInfo
    );

    fn_node := InstNode.new(elem, InstNode.EMPTY_NODE());
    fn_node := Function.instFunctionNode(fn_node, NFInstContext.FUNCTION, Absyn.dummyInfo);
    fn :: _ := Function.typeNodeCache(fn_node);
  end createExtractorModelDummyFn;

  function createExtractorModelDummyFnInput
    input Variable var;
    output SCode.Element inputElem;
  algorithm
    inputElem := SCode.Element.COMPONENT(
      ComponentRef.toFlatString(var.name, BaseModelica.defaultFormat),
      SCode.defaultPrefixes,
      SCode.defaultInputAttr,
      REAL_TYPE_SPEC,
      SCode.Mod.NOMOD(),
      SCode.noComment,
      NONE(),
      Absyn.dummyInfo
    );
  end createExtractorModelDummyFnInput;

  function createExtractorModelDummyEq
    input Variable var;
    input String varType;
    input Function fn;
    input list<Expression> args;
          output Equation eq;
    input output FunctionTree funcs;
    input output Integer index;
  protected
    Function indexed_fn;
    Absyn.Path fn_name;
    DAE.ElementSource src = DAE.emptyElementSource;
    String var_name;
  algorithm
    while true loop
      index := index + 1;
      fn_name := Absyn.Path.IDENT("f" + String(index));

      if not FunctionTree.hasKey(funcs, fn_name) then
        break;
      end if;
    end while;

    indexed_fn := Function.setName(fn_name, fn);
    var_name := ComponentRef.toString(Variable.name(var));
    src := ElementSource.addCommentToSource(src,
      SOME(SCode.Comment.COMMENT(NONE(), SOME("Dummy equation for " + var_name + " " + varType + " variable"))));

    eq := Equation.makeEquality(
      Expression.REAL(0),
      Expression.CALL(Call.makeTypedCall(indexed_fn, args, Variability.CONTINUOUS, Purity.PURE)),
      Type.REAL(),
      src,
      InstNode.fromHandle(fn.node)
    );

    funcs := FunctionTree.add(funcs, fn_name, indexed_fn);
  end createExtractorModelDummyEq;

annotation(__OpenModelica_Interface="nf_frontend");
end NFInstUtil;

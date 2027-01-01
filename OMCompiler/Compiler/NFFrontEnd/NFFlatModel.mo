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

encapsulated uniontype NFFlatModel
  import Equation = NFEquation;
  import Algorithm = NFAlgorithm;
  import Variable = NFVariable;
  import BaseModelica;

protected
  import Absyn;
  import Binding = NFBinding;
  import Call = NFCall;
  import Class = NFClass;
  import ComplexType = NFComplexType;
  import Component = NFComponent;
  import DAE;
  import DAE.ElementSource;
  import Dimension = NFDimension;
  import ErrorExt;
  import ExpandExp = NFExpandExp;
  import Expression = NFExpression;
  import FlatModelicaUtil = NFFlatModelicaUtil;
  import Flatten = NFFlatten;
  import NFFlatten.FunctionTree;
  import FunctionInverse = NFFunctionInverse;
  import Inline = NFInline;
  import InstContext = NFInstContext;
  import IOStream;
  import Lookup = NFLookup;
  import MetaModelica.Dangerous.listReverseInPlace;
  import NFClassTree.ClassTree;
  import NFComponentRef.ComponentRef;
  import NFFunction.Function;
  import NFInstNode.InstNode;
  import NFPrefixes.AccessLevel;
  import NFPrefixes.Variability;
  import NFPrefixes.Visibility;
  import NFSubscript.Subscript;
  import Prefixes = NFPrefixes;
  import Restriction = NFRestriction;
  import Scalarize = NFScalarize;
  import SCode;
  import SCodeUtil;
  import Statement = NFStatement;
  import StringUtil;
  import Type = NFType;
  import Typing = NFTyping;
  import UnorderedMap;
  import Util;

  import FlatModel = NFFlatModel;

  type TypeMap = UnorderedMap<Absyn.Path, Type>;

public
  record FLAT_MODEL
    Absyn.Path name;
    Restriction restriction;
    Boolean isPartial;
    list<Variable> variables;
    list<Equation> equations;
    list<Equation> initialEquations;
    list<Algorithm> algorithms;
    list<Algorithm> initialAlgorithms;
    list<Expression> constraints "Optimica constraint sections";
    list<tuple<String, Expression>> optimizationAttributes "Optimica class attributes, e.g. objective";
    ElementSource source;
    Integer outsideEquations = 0 "Equations of unconnected overdetermined connectors, only for checkModel";
  end FLAT_MODEL;

  function mapExp
    input output FlatModel flatModel;
    input MapFn fn;

    partial function MapFn
      input output Expression exp;
    end MapFn;
  algorithm
    flatModel.variables := list(Variable.mapExpShallow(v, fn) for v in flatModel.variables);
    flatModel.equations := Equation.mapExpList(flatModel.equations, fn);
    flatModel.initialEquations := Equation.mapExpList(flatModel.initialEquations, fn);
    flatModel.algorithms := Algorithm.mapExpList(flatModel.algorithms, fn);
    flatModel.initialAlgorithms := Algorithm.mapExpList(flatModel.initialAlgorithms, fn);
  end mapExp;

  function mapEquations
    input output FlatModel flatModel;
    input MapFn fn;

    partial function MapFn
      input output Equation eq;
    end MapFn;
  algorithm
    flatModel.equations := list(Equation.map(eq, fn) for eq in flatModel.equations);
    flatModel.initialEquations := list(Equation.map(eq, fn) for eq in flatModel.initialEquations);
  end mapEquations;

  function mapAlgorithms
    input output FlatModel flatModel;
    input MapFn fn;

    partial function MapFn
      input output Algorithm alg;
    end MapFn;
  algorithm
    flatModel.algorithms := list(fn(alg) for alg in flatModel.algorithms);
    flatModel.initialAlgorithms := list(fn(alg) for alg in flatModel.initialAlgorithms);
  end mapAlgorithms;

  function fullName
    input FlatModel flatModel;
    output String name = AbsynUtil.pathString(flatModel.name);
  end fullName;

  function className
    input FlatModel flatModel;
    output String name = AbsynUtil.pathLastIdent(flatModel.name);
  end className;

  function toString
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
    output String str = IOStream.string(toStream(flatModel, functions, printBindingTypes));
  end toString;

  function printString
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
  protected
    IOStream.IOStream s;
  algorithm
    s := toStream(flatModel, functions, printBindingTypes);
    IOStream.print(s, IOStream.stdOutput);
  end printString;

  function toStream
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
    output IOStream.IOStream s;
  algorithm
    s := IOStream.create(getInstanceName(), IOStream.IOStreamType.LIST());
    s := appendStream(flatModel, functions, printBindingTypes, s);
  end toStream;

  function appendStream
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
    input output IOStream.IOStream s;
  protected
    String name = className(flatModel);
  algorithm
    for fn in FunctionTree.listValues(functions) loop
      s := Function.toStream(fn, "", s);
      s := IOStream.append(s, ";\n\n");
    end for;

    s := IOStream.append(s, "class " + name + "\n");

    for v in flatModel.variables loop
      s := Variable.toStream(v, "  ", printBindingTypes, s);
      s := IOStream.append(s, ";\n");
    end for;

    if not listEmpty(flatModel.initialEquations) then
      s := IOStream.append(s, "initial equation\n");
      s := Equation.toStreamList(flatModel.initialEquations, "  ", s);
    end if;

    if not listEmpty(flatModel.equations) then
      s := IOStream.append(s, "equation\n");
      s := Equation.toStreamList(flatModel.equations, "  ", s);
    end if;

    for alg in flatModel.initialAlgorithms loop
      if not listEmpty(alg.statements) then
        s := IOStream.append(s, "initial algorithm\n");
        s := Statement.toStreamList(alg.statements, "  ", s);
      end if;
    end for;

    for alg in flatModel.algorithms loop
      if not listEmpty(alg.statements) then
        s := IOStream.append(s, "algorithm\n");
        s := Statement.toStreamList(alg.statements, "  ", s);
      end if;
    end for;

    s := IOStream.append(s, "end " + name + ";\n");
  end appendStream;

  function toFlatString
    "Returns a string containing the flat Modelica representation of the given model."
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
    output String str = IOStream.string(toFlatStream(flatModel, functions, printBindingTypes));
  end toFlatString;

  function printFlatString
    "Prints a flat Modelica representation of the given model to standard output."
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
  protected
    IOStream.IOStream s;
  algorithm
    s := toFlatStream(flatModel, functions, printBindingTypes);
    IOStream.print(s, IOStream.stdOutput);
  end printFlatString;

  function toFlatStream
    "Returns a new IOStream containing the flat Modelica representation of the given model."
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
    output IOStream.IOStream s;
  algorithm
    s := IOStream.create(className(flatModel), IOStream.IOStreamType.LIST());
    s := appendFlatStream(flatModel, functions, printBindingTypes, s);
  end toFlatStream;

  function appendFlatStream
    "Appends the flat Modelica representation of the given model to an existing IOStream."
    input FlatModel flatModel;
    input FunctionTree functions;
    input Boolean printBindingTypes = false;
    input output IOStream.IOStream s;
  protected
    FlatModel flat_model = flatModel;
    String name = Util.makeQuotedIdentifier(className(flatModel));
    BaseModelica.OutputFormat format;
    Boolean scalarize;
    list<Function> funcs = FunctionTree.listValues(functions);
  algorithm
    format := BaseModelica.formatFromFlags();
    scalarize := Flags.isConfigFlagSet(Flags.BASE_MODELICA_OPTIONS, "scalarize");

    if Flags.getConfigString(Flags.OBFUSCATE) == "protected" or
       Flags.getConfigString(Flags.OBFUSCATE) == "encrypted" then
      flat_model := obfuscate(flat_model);
    end if;

    if BaseModelica.inlineFunctions() then
      (flat_model, funcs) := inlineFunctions(flat_model);
    end if;

    if scalarize then
      flat_model.variables := Scalarize.scalarizeVariables(flat_model.variables, forceScalarize = true);
      flat_model.equations := Equation.splitRecordEquations(flat_model.equations);
      flat_model.equations := Scalarize.scalarizeEquations(flat_model.equations, forceScalarize = true);
      flat_model.initialEquations := Equation.splitRecordEquations(flat_model.initialEquations);
      flat_model.initialEquations := Scalarize.scalarizeEquations(flat_model.initialEquations, forceScalarize = true);
      flat_model.algorithms := list(Flatten.unrollForStatementsInAlg(a) for a in flat_model.algorithms);
      flat_model.initialAlgorithms := list(Flatten.unrollForStatementsInAlg(a) for a in flat_model.initialAlgorithms);
      flat_model := mapExp(flat_model, ExpandExp.expandCallArgs);
    else
      if format.recordMode == BaseModelica.RecordMode.WITH_RECORDS then
        flat_model.variables := reconstructRecordInstances(flat_model.variables, format);
      end if;

      flat_model.variables := List.filterOnFalse(flat_model.variables, Variable.isEmptyArray);
    end if;

    if format.moveBindings then
      flat_model := moveBindings(flat_model);
    end if;

    s := IOStream.append(s, "//! base 0.1.0\n");
    s := IOStream.append(s, "package " + name + "\n");

    for fn in funcs loop
      if not (Function.isDefaultRecordConstructor(fn) or Function.isExternalObjectConstructorOrDestructor(fn)) then
        // Function parameters are not affected by the scalarization mode, so use default format here.
        s := Function.toFlatStream(fn, BaseModelica.defaultFormat, "  ", s);
        s := IOStream.append(s, ";\n\n");
      end if;
    end for;

    for ty in collectFlatTypes(flat_model, funcs) loop
      s := Type.toFlatDeclarationStream(ty, format, "  ", s);
      s := IOStream.append(s, ";\n\n");
    end for;

    s := IOStream.append(s, "  model " + name);
    s := FlatModelicaUtil.appendElementSourceCommentString(flat_model.source, s);
    s := IOStream.append(s, "\n");

    for v in flat_model.variables loop
      s := Variable.toFlatStream(v, format, "    ", printBindingTypes, s);
      s := IOStream.append(s, ";\n");
    end for;

    if not listEmpty(flat_model.initialEquations) then
      s := IOStream.append(s, "  initial equation\n");
      s := Equation.toFlatStreamList(flat_model.initialEquations, format, "    ", s);
    end if;

    if not listEmpty(flat_model.equations) then
      s := IOStream.append(s, "  equation\n");
      s := Equation.toFlatStreamList(flat_model.equations, format, "    ", s);
    end if;

    for alg in flat_model.initialAlgorithms loop
      if not listEmpty(alg.statements) then
        s := IOStream.append(s, "  initial algorithm\n");
        s := Statement.toFlatStreamList(alg.statements, format, "    ", s);
      end if;
    end for;

    for alg in flat_model.algorithms loop
      if not listEmpty(alg.statements) then
        s := IOStream.append(s, "  algorithm\n");
        s := Statement.toFlatStreamList(alg.statements, format, "    ", s);
      end if;
    end for;

    s := FlatModelicaUtil.appendElementSourceCommentAnnotation(flat_model.source,
      NFFlatModelicaUtil.ElementType.ROOT_CLASS, "    ", ";\n", s);
    s := IOStream.append(s, "  end " + name + ";\n");
    s := IOStream.append(s, "end " + name + ";\n");
  end appendFlatStream;

  function inlineFunctions
    "Tries to inline all function calls in the flat model, and returns the new
     flat model and a list of functions that couldn't be inlined."
    input output FlatModel flatModel;
          output list<Function> remainingFuncs;
  protected
    UnorderedSet<Function> funcs;
  algorithm
    funcs := UnorderedSet.new(Function.nameHash, Function.nameEqual);
    flatModel := mapExp(flatModel, function Expression.map(func = function inlineFunctions_traverser(funcs = funcs)));
    remainingFuncs := UnorderedSet.toList(funcs);
  end inlineFunctions;

  function inlineFunctions_traverser
    input Expression exp;
    input UnorderedSet<Function> funcs;
    output Expression outExp;
  protected
    Function fn;
  algorithm
    outExp := match exp
      case Expression.CALL()
        algorithm
          fn := Call.typedFunction(exp.call);

          if Function.isBuiltin(fn) then
            outExp := exp;
          else
            outExp := Inline.inlineCallExp(exp, forceInline = true);

            if referenceEq(exp, outExp) then
              // If the call wasn't inlined, add it to the set of remaining functions.
              collectFunction(fn, funcs);
            else
              // Otherwise, collect any calls in the new expression that couldn't be inlined.
              Expression.apply(outExp, function collectFunctions(funcs = funcs));
            end if;
          end if;
        then
          outExp;

      else exp;
    end match;
  end inlineFunctions_traverser;

  function collectFunctions
    input Expression exp;
    input UnorderedSet<Function> funcs;
  algorithm
    () := match exp
      case Expression.CALL()
        algorithm
          collectFunction(Call.typedFunction(exp.call), funcs);
        then
          ();

      else ();
    end match;
  end collectFunctions;

  function collectFunction
    input Function fn;
    input UnorderedSet<Function> funcs;
  algorithm
    if not Function.isBuiltin(fn) then
      UnorderedSet.add(fn, funcs);

      for fn_der in fn.derivatives loop
        for der_fn in Function.getCachedFuncs(InstNode.borrow(fn_der.derivativeFn)) loop
          UnorderedSet.add(der_fn, funcs);
        end for;
      end for;

      for fn_inv in fn.inverses loop
        UnorderedSet.add(FunctionInverse.getFunction(fn_inv), funcs);
      end for;
    end if;
  end collectFunction;

  function collectFlatTypes
    input FlatModel flatModel;
    input list<Function> functions;
    output list<Type> outTypes;
  protected
    TypeMap types;
  algorithm
    types := UnorderedMap.new<Type>(AbsynUtil.pathHash, AbsynUtil.pathEqual);
    List.map1_0(flatModel.variables, collectVariableFlatTypes, types);
    List.map1_0(flatModel.equations, collectEquationFlatTypes, types);
    List.map1_0(flatModel.initialEquations, collectEquationFlatTypes, types);
    List.map1_0(flatModel.algorithms, collectAlgorithmFlatTypes, types);
    List.map1_0(flatModel.initialAlgorithms, collectAlgorithmFlatTypes, types);
    List.map1_0(functions, collectFunctionFlatTypes, types);
    outTypes := UnorderedMap.valueList(types);
    outTypes := list(typeFlatType(ty) for ty in outTypes);
  end collectFlatTypes;

  function collectVariableFlatTypes
    input Variable var;
    input TypeMap types;
  algorithm
    collectFlatType(var.ty, types);
    collectBindingFlatTypes(var.binding, types);

    for attr in var.typeAttributes loop
      collectBindingFlatTypes(Util.tuple22(attr), types);
    end for;
  end collectVariableFlatTypes;

  function collectFlatType
    input Type ty;
    input TypeMap types;
  algorithm
    () := match ty
      case Type.ENUMERATION()
        guard not Type.isBuiltinEnumeration(ty)
        algorithm
          UnorderedMap.tryAdd(ty.typePath, ty, types);
        then
          ();

      case Type.ARRAY()
        algorithm
          Dimension.foldExpList(ty.dimensions, collectExpFlatTypes_traverse, types);
          collectFlatType(ty.elementType, types);
        then
          ();

      case Type.COMPLEX(complexTy = ComplexType.RECORD())
        algorithm
          if not UnorderedMap.contains(InstNode.scopePath(Type.complexNode(ty)), types) then
            UnorderedMap.add(InstNode.scopePath(Type.complexNode(ty)), ty, types);

            for c in ClassTree.getComponents(Class.classTree(InstNode.getClass(Type.complexNode(ty)))) loop
              collectComponentFlatTypes(c, types);
            end for;
          end if;
        then
          ();

      case Type.COMPLEX(complexTy = ComplexType.EXTERNAL_OBJECT())
        algorithm
          UnorderedMap.tryAdd(InstNode.scopePath(Type.complexNode(ty)), ty, types);
        then
          ();

      case Type.FUNCTION(fnType = NFType.FunctionType.FUNCTIONAL_PARAMETER)
        algorithm
          UnorderedMap.tryAdd(InstNode.scopePath(InstNode.fromHandle(ty.fn.node)), ty, types);
        then
          ();

      else ();
    end match;
  end collectFlatType;

  function collectBindingFlatTypes
    input Binding binding;
    input TypeMap types;
  algorithm
    if Binding.isExplicitlyBound(binding) then
      collectExpFlatTypes(Binding.getTypedExp(binding), types);
    end if;
  end collectBindingFlatTypes;

  function collectEquationFlatTypes
    input Equation eq;
    input TypeMap types;
  algorithm
    () := match eq
      case Equation.EQUALITY()
        algorithm
          collectExpFlatTypes(eq.lhs, types);
          collectExpFlatTypes(eq.rhs, types);
          collectFlatType(eq.ty, types);
        then
          ();

      case Equation.FOR()
        algorithm
          if isSome(eq.range) then
            collectExpFlatTypes(Util.getOption(eq.range), types);
          end if;

          List.map1_0(eq.body, collectEquationFlatTypes, types);
        then
          ();

      case Equation.IF()
        algorithm
          List.map1_0(eq.branches, collectEqBranchFlatTypes, types);
        then
          ();

      case Equation.WHEN()
        algorithm
          List.map1_0(eq.branches, collectEqBranchFlatTypes, types);
        then
          ();

      case Equation.ASSERT()
        algorithm
          collectExpFlatTypes(eq.condition, types);
          collectExpFlatTypes(eq.message, types);
          collectExpFlatTypes(eq.level, types);
        then
          ();

      case Equation.TERMINATE()
        algorithm
          collectExpFlatTypes(eq.message, types);
        then
          ();

      case Equation.REINIT()
        algorithm
          collectExpFlatTypes(eq.reinitExp, types);
        then
          ();

      case Equation.NORETCALL()
        algorithm
          collectExpFlatTypes(eq.exp, types);
        then
          ();

      else ();
    end match;
  end collectEquationFlatTypes;

  function collectEqBranchFlatTypes
    input Equation.Branch branch;
    input TypeMap types;
  algorithm
    () := match branch
      case Equation.Branch.BRANCH()
        algorithm
          collectExpFlatTypes(branch.condition, types);
          List.map1_0(branch.body, collectEquationFlatTypes, types);
        then
          ();

      else ();
    end match;
  end collectEqBranchFlatTypes;

  function collectAlgorithmFlatTypes
    input Algorithm alg;
    input TypeMap types;
  algorithm
    collectStatementsFlatTypes(alg.statements, types);
  end collectAlgorithmFlatTypes;

  function collectStatementsFlatTypes
    input list<Statement> statements;
    input TypeMap types;
  algorithm
    for s in statements loop
      collectStatementFlatTypes(s, types);
    end for;
  end collectStatementsFlatTypes;

  function collectStatementFlatTypes
    input Statement stmt;
    input TypeMap types;
  algorithm
    () := match stmt
      case Statement.ASSIGNMENT()
        algorithm
          collectExpFlatTypes(stmt.lhs, types);
          collectExpFlatTypes(stmt.rhs, types);
          collectFlatType(stmt.ty, types);
        then
          ();

      case Statement.FOR()
        algorithm
          collectStatementsFlatTypes(stmt.body, types);
          collectExpFlatTypes(Util.getOption(stmt.range), types);
        then
          ();

      case Statement.IF()
        algorithm
          List.map1_0(stmt.branches, collectStmtBranchFlatTypes, types);
        then
          ();

      case Statement.WHEN()
        algorithm
          List.map1_0(stmt.branches, collectStmtBranchFlatTypes, types);
        then
          ();

      case Statement.ASSERT()
        algorithm
          collectExpFlatTypes(stmt.condition, types);
          collectExpFlatTypes(stmt.message, types);
          collectExpFlatTypes(stmt.level, types);
        then
          ();

      case Statement.TERMINATE()
        algorithm
          collectExpFlatTypes(stmt.message, types);
        then
          ();

      case Statement.REINIT()
        algorithm
          collectExpFlatTypes(stmt.cref, types);
          collectExpFlatTypes(stmt.reinitExp, types);
        then
          ();

      case Statement.NORETCALL()
        algorithm
          collectExpFlatTypes(stmt.exp, types);
        then
          ();

      case Statement.WHILE()
        algorithm
          collectExpFlatTypes(stmt.condition, types);
          collectStatementsFlatTypes(stmt.body, types);
        then
          ();

      else ();
    end match;
  end collectStatementFlatTypes;

  function collectStmtBranchFlatTypes
    input tuple<Expression, list<Statement>> branch;
    input TypeMap types;
  algorithm
    collectExpFlatTypes(Util.tuple21(branch), types);
    collectStatementsFlatTypes(Util.tuple22(branch), types);
  end collectStmtBranchFlatTypes;

  function collectExpFlatTypes
    input Expression exp;
    input TypeMap types;
  algorithm
    Expression.fold(exp, collectExpFlatTypes_traverse, types);
  end collectExpFlatTypes;

  function collectExpFlatTypes_traverse
    input Expression exp;
    input output TypeMap types;
  algorithm
    collectFlatType(Expression.typeOf(exp), types);
  end collectExpFlatTypes_traverse;

  function collectFunctionFlatTypes
    input Function fn;
    input TypeMap types;
  algorithm
    ClassTree.applyComponents(Class.classTree(InstNode.getClass(InstNode.fromHandle(fn.node))),
      function collectComponentFlatTypes(types = types));

    if not Function.isExternal(fn) then
      collectStatementsFlatTypes(Function.getBody(fn), types);
    end if;
  end collectFunctionFlatTypes;

  function collectComponentFlatTypes
    input InstNode component;
    input TypeMap types;
  protected
    Component comp;
  algorithm
    comp := InstNode.component(component);
    collectFlatType(Component.getType(comp), types);
    collectBindingFlatTypes(Component.getBinding(comp), types);
  end collectComponentFlatTypes;

  function reconstructRecordInstances
    "Replaces the variables of record fields with variables for the outermost
     records that they are a part of."
    input list<Variable> variables;
    input BaseModelica.OutputFormat format;
    output list<Variable> outVariables = {};
  protected
    list<Variable> rest_vars = variables, record_vars;
    Variable var;
    ComponentRef record_cr;
  algorithm
    while not listEmpty(rest_vars) loop
      record_cr := outermostRecord(Variable.name(listHead(rest_vars)));

      if ComponentRef.isEmpty(record_cr) then
        var :: rest_vars := rest_vars;
      else
        (record_vars, rest_vars) := splitRecordVariables(record_cr, rest_vars);
        var := reconstructRecordInstance(record_cr, record_vars);
      end if;

      outVariables := var :: outVariables;
    end while;

    outVariables := listReverseInPlace(outVariables);

    // r[1] is a part of the name in the scalarized format, 'r[1]'.'x'.
    if format.scalarizeMode <> BaseModelica.ScalarizeMode.SCALARIZED then
      outVariables := mergeRecordArrays(outVariables);
    end if;
  end reconstructRecordInstances;

  function outermostRecord
    "Returns the outermost record that a variable is a part of, or an empty cref."
    input ComponentRef cref;
    output ComponentRef recordName = ComponentRef.EMPTY();
  protected
    ComponentRef parent = ComponentRef.rest(cref);
  algorithm
    while not ComponentRef.isEmpty(parent) and Type.isRecord(ComponentRef.getSubscriptedType(parent)) loop
      recordName := parent;
      parent := ComponentRef.rest(parent);
    end while;
  end outermostRecord;

  function splitRecordVariables
    "Splits off the variables at the beginning of the list that are a part of the record."
    input ComponentRef recordName;
    input list<Variable> variables;
    output list<Variable> recordVars = {};
    output list<Variable> restVars = variables;
  protected
    Integer depth = ComponentRef.depth(recordName);
  algorithm
    while not listEmpty(restVars) and
          ComponentRef.isEqual(crefPart(Variable.name(listHead(restVars)), depth), recordName) loop
      recordVars := listHead(restVars) :: recordVars;
      restVars := listRest(restVars);
    end while;

    recordVars := listReverseInPlace(recordVars);
  end splitRecordVariables;

  function crefPart
    "Returns the first parts of a cref, a.b for a.b.c and depth 2."
    input ComponentRef cref;
    input Integer depth;
    output ComponentRef part = cref;
  algorithm
    for i in depth + 1:ComponentRef.depth(cref) loop
      part := ComponentRef.rest(part);
    end for;
  end crefPart;

  function reconstructRecordInstance
    "Reconstructs a record instance variable from its individual field variables."
    input ComponentRef recordName;
    input list<Variable> variables;
    output Variable recordVar;
  protected
    InstNode record_node;
    Component record_comp;
    Type record_ty;
    list<Variable> rest_vars = variables, field_vars, fields = {};
    Variable field;
    Integer depth = ComponentRef.depth(recordName) + 1;
    Expression record_exp;
    Binding record_binding;
    SourceInfo info;
  algorithm
    record_node := ComponentRef.node(recordName);
    record_comp := InstNode.component(record_node);
    record_ty := ComponentRef.getSubscriptedType(recordName);
    info := InstNode.info(record_node);

    while not listEmpty(rest_vars) loop
      field := listHead(rest_vars);

      if ComponentRef.depth(field.name) > depth then
        (field_vars, rest_vars) := splitRecordVariables(crefPart(field.name, depth), rest_vars);
        field := reconstructRecordInstance(crefPart(field.name, depth), field_vars);
      else
        rest_vars := listRest(rest_vars);
      end if;

      fields := field :: fields;
    end while;

    fields := mergeRecordArrays(listReverseInPlace(fields));

    // Reconstruct the record instance binding if possible. If any field is
    // missing a binding we assume that the record instance didn't have a
    // binding in the first place, or that the binding was moved to an equation
    // during flattening.
    if listLength(fields) == listLength(Type.recordFields(record_ty)) and
       List.all(list(f.binding for f in fields), Binding.hasExp) then
      record_exp := Expression.makeRecord(InstNode.scopePath(InstNode.classScope(record_node)),
        record_ty, list(Binding.getExp(f.binding) for f in fields));
      record_binding := Binding.makeFlat(record_exp, Component.variability(record_comp), NFBinding.Source.GENERATED, info);
    else
      record_binding := NFBinding.EMPTY_BINDING;
    end if;

    recordVar := Variable.VARIABLE(recordName, record_ty, record_binding, InstNode.visibility(record_node),
      Component.getAttributes(record_comp), {}, fields, Component.comment(record_comp), info, NFBackendExtension.DUMMY_BACKEND_INFO);
  end reconstructRecordInstance;

  function mergeRecordArrays
    "Replaces the elements of arrays of records, r[1] and r[2], with one variable r."
    input list<Variable> variables;
    output list<Variable> outVariables = {};
  protected
    list<Variable> rest_vars = variables, elements;
    Variable var;
    ComponentRef array_cr;
    list<Dimension> dims;
  algorithm
    while not listEmpty(rest_vars) loop
      var := listHead(rest_vars);

      if ComponentRef.isEmpty(var.name) or listEmpty(ComponentRef.getSubscripts(var.name)) or
         not Type.isRecord(var.ty) then
        rest_vars := listRest(rest_vars);
      else
        array_cr := ComponentRef.setSubscripts({}, var.name);
        elements := {};

        while not listEmpty(rest_vars) and
              ComponentRef.isEqual(ComponentRef.setSubscripts({}, Variable.name(listHead(rest_vars))), array_cr) loop
          elements := listHead(rest_vars) :: elements;
          rest_vars := listRest(rest_vars);
        end while;

        dims := Type.arrayDims(ComponentRef.nodeType(var.name));
        var := mergeArrayElements(listReverseInPlace(elements), dims);
        var.name := array_cr;
      end if;

      outVariables := var :: outVariables;
    end while;

    outVariables := listReverseInPlace(outVariables);
  end mergeRecordArrays;

  function mergeArrayElements
    "Creates an array variable from its elements. The attributes and the
     bindings of the elements become arrays."
    input list<Variable> elements;
    input list<Dimension> dims;
    output Variable var = listHead(elements);
  protected
    String name;
    list<Binding> bindings;
    list<tuple<String, Binding>> type_attrs = {};
  algorithm
    for attr in listReverse(var.typeAttributes) loop
      name := Util.tuple21(attr);
      bindings := list(Util.tuple22(a) for a guard Util.tuple21(a) == name in
        List.flatten(list(v.typeAttributes for v in elements)));
      type_attrs := (name, mergeBindings(bindings, dims)) :: type_attrs;
    end for;

    var.ty := Type.liftArrayLeftList(var.ty, dims);
    var.typeAttributes := type_attrs;
    var.binding := mergeBindings(list(v.binding for v in elements), dims);
    var.children := list(mergeArrayElements(c, dims) for c in List.transposeList(list(v.children for v in elements)));
  end mergeArrayElements;

  function mergeBindings
    input list<Binding> bindings;
    input list<Dimension> dims;
    output Binding binding = listHead(bindings);
  protected
    Expression exp;
  algorithm
    if List.all(bindings, Binding.hasExp) then
      exp := Expression.arrayFromList(list(Binding.getExp(b) for b in bindings),
        Expression.typeOf(Binding.getExp(binding)), dims);
      binding := Binding.makeFlat(exp, Binding.variability(binding), Binding.source(binding), Binding.getInfo(binding));
    else
      binding := NFBinding.EMPTY_BINDING;
    end if;
  end mergeBindings;

  function typeFlatType
    input output Type ty;
  algorithm
    () := match ty
      case Type.COMPLEX(complexTy = ComplexType.RECORD())
        algorithm
          Typing.typeBindings(Type.complexNode(ty), NFInstContext.CLASS);
        then
          ();

      else ();
    end match;
  end typeFlatType;

protected
  type ObfuscationMap = UnorderedMap<InstNode, String>;

public
  function obfuscate
    input output FlatModel flatModel;
  protected
    ObfuscationMap obfuscation_map;
    Boolean only_encrypted;
  algorithm
    only_encrypted := Flags.getConfigString(Flags.OBFUSCATE) == "encrypted";
    obfuscation_map := UnorderedMap.new<String>(InstNode.hash, InstNode.refEqual);

    for v in flatModel.variables loop
      addObfuscatedVariable(v, only_encrypted, obfuscation_map);
    end for;

    flatModel.variables := list(obfuscateVariable(v, obfuscation_map) for v in flatModel.variables);
    flatModel := mapEquations(flatModel, function obfuscateEquation(obfuscationMap = obfuscation_map));
    flatModel := mapAlgorithms(flatModel, function obfuscateAlgorithm(obfuscationMap = obfuscation_map));
  end obfuscate;

  function addObfuscatedVariable
    input Variable var;
    input Boolean onlyEncrypted;
    input ObfuscationMap obfuscationMap;
  protected
    list<InstNode> nodes;
    Boolean hide_protected;
  algorithm
    hide_protected := Variable.isProtected(var) and (not onlyEncrypted or Variable.isEncrypted(var));
    nodes := ComponentRef.nodes(var.name);
    // Everything below the first hidden node is hidden too.
    while not listEmpty(nodes) and isVisibleNode(listHead(nodes), hide_protected) loop
      nodes := listRest(nodes);
    end while;

    for node in nodes loop
      UnorderedMap.tryAdd(node, "n" + String(UnorderedMap.size(obfuscationMap) + 1), obfuscationMap);
    end for;
  end addObfuscatedVariable;

  function isVisibleNode
    input InstNode node;
    input Boolean hideProtected;
    output Boolean visible;
  algorithm
    if hideProtected and InstNode.isProtected(node) then
      visible := false;
    elseif Variable.isEncryptedNode(node) then
      visible := isAccessibleEncryptedNode(node);
    else
      visible := true;
    end if;
  end isVisibleNode;

  function isAccessibleEncryptedNode
    "Whether the access level of the class a component of an encrypted class is
     declared in lets the user see that component, see Modelica Specification
     section 18.9 (Protection)."
    input InstNode node;
    output Boolean accessible;
  protected
    AccessLevel access;
    Component comp;
    Boolean is_interface;
  algorithm
    if not InstNode.isComponent(node) then
      accessible := true;
      return;
    end if;

    access := Util.getOptionOrDefault(InstNode.getAccessLevel(node), AccessLevel.DOCUMENTATION);

    if access >= AccessLevel.NON_PACKAGE_TEXT then
      accessible := true;
    elseif access < AccessLevel.ICON or InstNode.isProtected(node) then
      accessible := false;
    else
      comp := InstNode.component(node);
      is_interface := Component.variability(comp) <= Variability.NON_STRUCTURAL_PARAMETER or
                      Component.isInput(comp) or Component.isOutput(comp) or
                      Component.isConnector(comp);

      if access >= AccessLevel.DIAGRAM then
        accessible := is_interface or hasPlacement(comp);
      else
        accessible := is_interface;
      end if;
    end if;
  end isAccessibleEncryptedNode;

  function hasPlacement
    input Component comp;
    output Boolean res;
  protected
    SCode.Annotation ann;
  algorithm
    res := match Component.comment(comp)
      case SCode.COMMENT(annotation_ = SOME(ann))
        then not SCodeUtil.isEmptyMod(SCodeUtil.lookupAnnotation(ann, "Placement"));
      else false;
    end match;
  end hasPlacement;

  function obfuscateVariable
    input output Variable var;
    input ObfuscationMap obfuscationMap;
  protected
    Boolean renamed;
  algorithm
    renamed := List.any(ComponentRef.nodes(var.name),
      function UnorderedMap.contains(map = obfuscationMap));
    var.name := obfuscateCref(var.name, obfuscationMap);
    var.comment := obfuscateComment(var.comment, ComponentRef.node(var.name),
      obfuscationMap, stripComment = (renamed and Variable.isEncrypted(var)) or not Variable.isAccessible(var));
    var := Variable.mapExpShallow(var, function obfuscateExp(obfuscationMap = obfuscationMap));
  end obfuscateVariable;

  function obfuscateCref
    input output ComponentRef cref;
    input ObfuscationMap obfuscationMap;
    output Boolean insideRecord = false;
  protected
    Option<String> name;
    ComponentRef rest_cref;
  algorithm
    () := match cref
      case ComponentRef.CREF()
        algorithm
          (rest_cref, insideRecord) := obfuscateCref(cref.restCref, obfuscationMap);
          cref.restCref := rest_cref;

          // Only obfuscate variables that do not belong to a record instance,
          // record field names need to be kept to keep them consistent with the
          // record constructors.
          if not insideRecord then
            name := UnorderedMap.get(ComponentRef.node(cref), obfuscationMap);

            if isSome(name) then
              cref.node := ComponentRef.storeNode(
                InstNode.rename(Util.getOption(name), ComponentRef.node(cref)));
            end if;
          end if;

          insideRecord := InstNode.isRecord(ComponentRef.node(cref));

          cref.subscripts := list(Subscript.mapShallowExp(s,
            function obfuscateExp(obfuscationMap = obfuscationMap)) for s in cref.subscripts);
        then
          ();

      else ();
    end match;
  end obfuscateCref;

  function obfuscateExp
    input output Expression exp;
    input ObfuscationMap obfuscationMap;
  algorithm
    exp := Expression.map(exp, function obfuscateExp_impl(obfuscationMap = obfuscationMap));
  end obfuscateExp;

  function obfuscateExpOpt
    input output Option<Expression> exp;
    input ObfuscationMap obfuscationMap;
  algorithm
    if isSome(exp) then
      exp := SOME(obfuscateExp(Util.getOption(exp), obfuscationMap));
    end if;
  end obfuscateExpOpt;

  function obfuscateExp_impl
    input output Expression exp;
    input ObfuscationMap obfuscationMap;
  algorithm
    () := match exp
      case Expression.CREF()
        algorithm
          exp.cref := obfuscateCref(exp.cref, obfuscationMap);
        then
          ();

      else ();
    end match;
  end obfuscateExp_impl;

  function obfuscateEquation
    input output Equation eq;
    input ObfuscationMap obfuscationMap;
  algorithm
    eq := Equation.setSource(obfuscateSource(Equation.source(eq), Equation.scope(eq), obfuscationMap), eq);
    eq := Equation.mapExpShallow(eq, function obfuscateExp(obfuscationMap = obfuscationMap));
  end obfuscateEquation;

  function obfuscateAlgorithm
    input output Algorithm alg;
    input ObfuscationMap obfuscationMap;
  algorithm
    alg.source := obfuscateSource(alg.source, InstNode.fromCell(alg.scope), obfuscationMap);
    alg.inputs := list(obfuscateCref(e, obfuscationMap) for e in alg.inputs);
    alg.outputs := list(obfuscateCref(e, obfuscationMap) for e in alg.outputs);
    alg.statements := list(Statement.map(s,
      function obfuscateStatement(scope = InstNode.fromCell(alg.scope), obfuscationMap = obfuscationMap)) for s in alg.statements);
  end obfuscateAlgorithm;

  function obfuscateStatement
    input output Statement stmt;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    stmt := Statement.setSource(obfuscateSource(Statement.source(stmt), scope, obfuscationMap), stmt);
    stmt := Statement.mapExpShallow(stmt, function obfuscateExp(obfuscationMap = obfuscationMap));
  end obfuscateStatement;

  function obfuscateSource
    input output DAE.ElementSource source;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    source.comment := list(obfuscateComment(c, scope, obfuscationMap) for c in source.comment);
  end obfuscateSource;

  function obfuscateCommentOpt
    input output Option<SCode.Comment> comment;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
    input Boolean stripComment = true;
  algorithm
    comment := Util.applyOption(comment,
      function obfuscateComment(scope = scope, obfuscationMap = obfuscationMap, stripComment = stripComment));
  end obfuscateCommentOpt;

  function obfuscateComment
    input output SCode.Comment comment;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
    input Boolean stripComment = true;
  algorithm
    comment.annotation_ := obfuscateAnnotationOpt(comment.annotation_, scope, obfuscationMap);

    if stripComment then
      comment.comment := NONE();
    end if;
  end obfuscateComment;

  function obfuscateAnnotationOpt
    input output Option<SCode.Annotation> ann;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    ann := Util.applyOption(ann,
      function obfuscateAnnotation(scope = scope, obfuscationMap = obfuscationMap));
  end obfuscateAnnotationOpt;

  function obfuscateAnnotation
    input output SCode.Annotation ann;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    ann.modification := obfuscateAnnotationMod(ann.modification, scope, obfuscationMap);
  end obfuscateAnnotation;

  function obfuscateAnnotationMod
    input output SCode.Mod mod;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    () := match mod
      case SCode.Mod.MOD()
        algorithm
          mod.subModLst := list(obfuscateAnnotationSubMod(s, scope, obfuscationMap)
            for s guard isAllowedAnnotation(s) in mod.subModLst);
          mod.binding := obfuscateAbsynExpOpt(mod.binding, scope, obfuscationMap);
        then
          ();

      else ();
    end match;
  end obfuscateAnnotationMod;

  function isAllowedAnnotation
    input SCode.SubMod mod;
    output Boolean allowed;
  algorithm
    allowed := match mod.ident
      case "Icon" then false;
      case "Diagram" then false;
      case "Dialog" then false;
      case "IconMap" then false;
      case "DiagramMap" then false;
      case "Placement" then false;
      case "Text" then false;
      case "Line" then false;
      case "defaultComponentName" then false;
      case "defaultComponentPrefixes" then false;
      case "missingInnerMessage" then false;
      case "obsolete" then false;
      case "unassignedMessage" then false;
      case "Protection" then false;
      case "Authorization" then false;
      else not StringUtil.startsWith(mod.ident, "__");
    end match;
  end isAllowedAnnotation;

  function obfuscateAnnotationSubMod
    input output SCode.SubMod mod;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    mod.mod := obfuscateAnnotationMod(mod.mod, scope, obfuscationMap);
  end obfuscateAnnotationSubMod;

  function obfuscateAbsynExpOpt
    input output Option<Absyn.Exp> exp;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    exp := Util.applyOption(exp,
      function obfuscateAbsynExp(scope = scope, obfuscationMap = obfuscationMap));
  end obfuscateAbsynExpOpt;

  function obfuscateAbsynExp
    input output Absyn.Exp exp;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  algorithm
    exp := AbsynUtil.traverseExp(exp, function obfuscateAbsynExpTraverse(scope = scope), obfuscationMap);
  end obfuscateAbsynExp;

  function obfuscateAbsynExpTraverse
    input output Absyn.Exp exp;
    input InstNode scope;
    input output ObfuscationMap obfuscationMap;
  algorithm
    () := match exp
      case Absyn.Exp.CREF()
        algorithm
          exp.componentRef := obfuscateAbsynCref(exp.componentRef, scope, obfuscationMap);
        then
          ();

      else ();
    end match;
  end obfuscateAbsynExpTraverse;

  function obfuscateAbsynCref
    input output Absyn.ComponentRef cref;
    input InstNode scope;
    input ObfuscationMap obfuscationMap;
  protected
    ComponentRef inst_cref;
    list<InstNode> nodes;
  algorithm
    ErrorExt.setCheckpoint(getInstanceName());
    try
      inst_cref := Lookup.lookupCref(cref, scope, NFInstContext.RELAXED);
      nodes := list(ComponentRef.node(c) for c in ComponentRef.toListReverse(inst_cref, includeScope = false));
      cref := obfuscateAbsynCref2(cref, nodes, obfuscationMap);
    else
    end try;
    ErrorExt.rollBack(getInstanceName());
  end obfuscateAbsynCref;

  function obfuscateAbsynCref2
    input output Absyn.ComponentRef cref;
    input list<InstNode> nodes;
    input ObfuscationMap obfuscationMap;
  protected
    InstNode node;
    list<InstNode> rest_nodes;
  algorithm
    () := match (cref, nodes)
      case (Absyn.ComponentRef.CREF_FULLYQUALIFIED(), _)
        algorithm
          cref.componentRef := obfuscateAbsynCref2(cref.componentRef, nodes, obfuscationMap);
        then
          ();

      case (Absyn.ComponentRef.CREF_QUAL(), node :: rest_nodes)
        guard InstNode.name(node) == cref.name
        algorithm
          cref.name := UnorderedMap.getOrDefault(node, obfuscationMap, cref.name);
          cref.componentRef := obfuscateAbsynCref2(cref.componentRef, rest_nodes, obfuscationMap);
        then
          ();

      case (Absyn.ComponentRef.CREF_IDENT(), node :: _)
        guard InstNode.name(node) == cref.name
        algorithm
          cref.name := UnorderedMap.getOrDefault(node, obfuscationMap, cref.name);
        then
          ();

      else ();
    end match;
  end obfuscateAbsynCref2;

  function hasArrayConnections
    input FlatModel flatModel;
    input Integer minSize = 100;
    output Boolean hasArrays = false;
  algorithm
    for eq in flatModel.equations loop
      if Equation.contains(eq, Equation.isConnect) then
        try
          hasArrays := Equation.sizeOf(eq) >= minSize;

          if hasArrays then
            return;
          end if;
        else
        end try;
      end if;
    end for;
  end hasArrayConnections;

  function removeNonTopLevelDirections
    input output FlatModel flatModel;
  algorithm
    // Keep the declared directions if --useLocalDirection=true has been set.
    if Flags.getConfigBool(Flags.USE_LOCAL_DIRECTION) then
      return;
    end if;

    flatModel.variables := list(Variable.removeNonTopLevelDirection(v) for v in flatModel.variables);
  end removeNonTopLevelDirections;

  function moveBindings
    "Moves binding equations of variables to the equation section of the flat model."
    input output FlatModel flatModel;
  protected
    list<Variable> vars = {};
    list<Equation> eqs = {};
  algorithm
    for var in flatModel.variables loop
      (var, eqs) := Variable.moveBinding(var, eqs);
      vars := var :: vars;
    end for;

    if not listEmpty(eqs) then
      flatModel.variables := listReverseInPlace(vars);
      flatModel.equations := listAppend(listReverseInPlace(eqs), flatModel.equations);
    end if;
  end moveBindings;

  annotation(__OpenModelica_Interface="nf_frontend");
end NFFlatModel;

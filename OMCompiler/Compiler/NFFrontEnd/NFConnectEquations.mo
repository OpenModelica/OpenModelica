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

encapsulated package NFConnectEquations
" file:        ConnectEquations.mo
  package:     ConnectEquations
  description: Functions that generate connect equations.

"

public
import CardinalityTable = NFCardinalityTable;
import ConnectionSets = NFConnectionSets.ConnectionSets;
import Connector = NFConnector;
import DAE;
import Equation = NFEquation;
import StreamFlowAlias = NFStreamFlowAlias;
import Variable = NFVariable;

protected
import ComponentRef = NFComponentRef;
import Config;
import ElementSource;
import Expression = NFExpression;
import Face = NFConnector.Face;
import AbsynUtil;
import List;
import NFPrefixes.{Variability, Purity, ConnectorType};
import Operator = NFOperator;
import Type = NFType;
import Call = NFCall;
import NFBuiltinFuncs;
import NFInstNode.InstNode;
import NFInstNode;
import Class = NFClass;
import Binding = NFBinding;
import NFFunction.Function;
import Global;
import BuiltinCall = NFBuiltinCall;
import ComplexType = NFComplexType;
import ExpandExp = NFExpandExp;
import Prefixes = NFPrefixes;
import Component = NFComponent;
import Ceval = NFCeval;
import MetaModelica.Dangerous.listReverseInPlace;
import SimplifyExp = NFSimplifyExp;
import UnorderedMap;
import Flatten = NFFlatten;
import Subscript = NFSubscript;
import Structural = NFStructural;
import Attributes = NFAttributes;
import Scalarize = NFScalarize;

constant Expression EQ_ASSERT_STR =
  Expression.STRING("Connected constants/parameters must be equal");
type ExpressionList = list<Expression>;

public
function generateEquations
  input array<list<Connector>> sets;
  input ConnectionSets.Sets connectionSets;
  input UnorderedMap<ComponentRef, Variable> variables;
  output list<Equation> equations = {};
  output UnorderedSet<ComponentRef> connectedLocalIOs;
  output list<list<Connector>> unhandledStreamSets = {};
protected
  partial function potFunc
    input list<Connector> elements;
    output list<Equation> equations;
    input output UnorderedSet<ComponentRef> connectedLocalIOs;
  end potFunc;

  list<Equation> set_eql;
  potFunc potfunc;
  Expression flowThreshold;
  ConnectorType.Type cty;
  Boolean flow_alias_elim = Flags.isSet(Flags.FLOW_ALIAS_ELIMINATION);
  Boolean acausal_component = Flags.getConfigBool(Flags.FMU_ACAUSAL_COMPONENT);
  UnorderedMap<ComponentRef, list<Expression>> potentials;
  Option<Function> residual_fn = NONE();
algorithm
  setGlobalRoot(Global.isInStream, NONE());
  connectedLocalIOs := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  //potfunc := if Config.orderConnections() then
  //  generatePotentialEquationsOrdered else generatePotentialEquations;
  potfunc := generatePotentialEquations;
  flowThreshold := Expression.REAL(Flags.getConfigReal(Flags.FLOW_THRESHOLD));

  potentials := if acausal_component then collectTopLevelPotentials(variables)
    else UnorderedMap.new<ExpressionList>(ComponentRef.hash, ComponentRef.isEqual);

  for set in sets loop
    cty := getSetType(set);

    if ConnectorType.isPotential(cty) then
      checkSignalSources(set);
      (set_eql, connectedLocalIOs) := potfunc(set, connectedLocalIOs);
    elseif ConnectorType.isFlow(cty) then
      if acausal_component and isOpenTopLevelFlow(set) then
        (set_eql, residual_fn) := generateConnectorResidual(listHead(set), potentials, residual_fn);
      else
        set_eql := generateFlowEquations(set);
      end if;
    elseif ConnectorType.isStream(cty) then
      if flow_alias_elim then
        // If doing flow alias elimination in stream connectors we need to
        // save the stream connectors and process them later.
        unhandledStreamSets := set :: unhandledStreamSets;
        set_eql := {};
      else
        set_eql := generateStreamEquations(set, flowThreshold, connectionSets, sets, variables, NONE());
      end if;
    else
      Error.addInternalError(getInstanceName() + " got connection set with invalid type '" +
        ConnectorType.toDebugString(cty) + "': " +
        List.toString(set, Connector.toString, List.Style.FLAT_CURLY), sourceInfo());
      fail();
    end if;

    equations := listAppend(set_eql, equations);
  end for;

  unhandledStreamSets := listReverseInPlace(unhandledStreamSets);
end generateEquations;

function generateStreamEquationsList
  "Generates equations for a list of stream sets, for handling the stream sets
   returned by generateEquations when flow alias elimination is used."
  input list<list<Connector>> sets;
  input ConnectionSets.Sets connectionSets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input StreamFlowAlias.Replacements replacements;
  output list<Equation> equations = {};
protected
  list<Equation> set_eql;
  Expression flow_threshold;
algorithm
  flow_threshold := Expression.REAL(Flags.getConfigReal(Flags.FLOW_THRESHOLD));

  for set in sets loop
    set_eql := generateStreamEquations(set, flow_threshold, connectionSets, setsArray, variables, SOME(replacements));
    equations := listAppend(set_eql, equations);
  end for;
end generateStreamEquationsList;

function evaluateOperators
  input Expression exp;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression evalExp;

  import NFOperator.Op;
algorithm
  evalExp := match exp
    local
      Call call;

    case Expression.CALL(call = call)
      then match call
        case Call.TYPED_CALL()
          then match Function.name(call.fn)
            case Absyn.IDENT("inStream")
              then evaluateInStream(Expression.toCref(listHead(call.arguments)), sets, setsArray, variables, ctable, replacements);
            case Absyn.IDENT("actualStream")
              algorithm
                (evalExp, _) :=
                evaluateActualStream(Expression.toCref(listHead(call.arguments)), sets, setsArray, variables, ctable, replacements);
              then
                evalExp;
            case Absyn.IDENT("cardinality")
              then CardinalityTable.evaluateCardinality(listHead(call.arguments), ctable);
            else evaluateOperatorsShallow(exp, sets, setsArray, variables, ctable, replacements);
          end match;

        // inStream/actualStream can't handle non-literal subscripts, so reductions and array
        // constructors containing such calls needs to be expanded to get rid of the iterators.
        case Call.TYPED_REDUCTION()
          guard Expression.contains(call.exp, isStreamCall)
          then evaluateOperatorReductionExp(exp, sets, setsArray, variables, ctable, replacements);

        case Call.TYPED_ARRAY_CONSTRUCTOR()
          guard Expression.contains(call.exp, isStreamCall)
          then evaluateOperatorArrayConstructorExp(exp, sets, setsArray, variables, ctable, replacements);

        else evaluateOperatorsShallow(exp, sets, setsArray, variables, ctable, replacements);
      end match;

    // Special case for flow * actualStream(s).
    case Expression.BINARY()
      guard Operator.isMultiplication(exp.operator) and
            Expression.contains(exp, function Expression.isCallNamed(name = "actualStream"))
      then evaluateActualStreamMul(ExpandExp.expand(exp), sets, setsArray, variables, ctable, replacements);

    // Only evaluate the branch that is taken if the condition is known, e.g. in an
    // expanded array constructor {if i <= n then inStream(c[i].h) else ... for i in 1:n+1}
    // the other branch may refer to connectors that don't exist.
    case Expression.IF()
      guard Expression.variability(exp.condition) <= Variability.STRUCTURAL_PARAMETER
      algorithm
        // The condition might still contain iterators, e.g. in a for-equation
        // that hasn't been unrolled yet. Keep both branches then.
        evalExp := Ceval.tryEvalExp(exp.condition);
      then
        if Expression.isTrue(evalExp) then
          evaluateOperators(exp.trueBranch, sets, setsArray, variables, ctable, replacements)
        elseif Expression.isFalse(evalExp) then
          evaluateOperators(exp.falseBranch, sets, setsArray, variables, ctable, replacements)
        else
          evaluateOperatorsShallow(exp, sets, setsArray, variables, ctable, replacements);

    else evaluateOperatorsShallow(exp, sets, setsArray, variables, ctable, replacements);
  end match;
end evaluateOperators;

function insideStreamMixing
  "inStream of a stream variable in a set of inside connectors: the mixing of
   the stream variables of the other connectors of the set."
  input ComponentRef streamCref;
  input list<Connector> others;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression exp = streamSumEquationExp({}, others,
    Expression.REAL(Flags.getConfigReal(Flags.FLOW_THRESHOLD)), Expression.fromCref(streamCref), variables, NONE());
end insideStreamMixing;

protected
function evaluateOperatorsShallow
  input Expression exp;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression evalExp;
algorithm
  evalExp := Expression.mapShallow(exp,
    function evaluateOperators(sets = sets, setsArray = setsArray, variables = variables,
                               ctable = ctable, replacements = replacements));
end evaluateOperatorsShallow;

function getSetType
  input list<Connector> set;
  output ConnectorType.Type cty;
algorithm
  // All connectors in a set should have the same type, so pick the first.
  Connector.CONNECTOR(cty = cty) :: _ := set;
end getSetType;

function checkSignalSources
  "Checks that a connection set has at most one source of a signal, see MLS 3.7
   section 9.3."
  input list<Connector> elements;
protected
  Option<Connector> source = NONE();
  Connector other;
algorithm
  for c in elements loop
    if isSignalSource(c) then
      if isSome(source) then
        SOME(other) := source;
        Error.addStrictMessage(Error.CONNECT_TWO_SOURCES,
          {ComponentRef.toString(other.name), ComponentRef.toString(c.name)}, Connector.getInfo(c));
        return;
      end if;

      source := SOME(c);
    end if;
  end for;
end checkSignalSources;

function isSignalSource
  "An inside output or a public outside input. The direction of the elements of
   expandable connectors is not known."
  input Connector conn;
  output Boolean res;
protected
  Boolean inside = Connector.isInside(conn);
  ComponentRef cref = conn.name;
  InstNode node;
algorithm
  res := if inside then ComponentRef.isOutput(cref) else ComponentRef.isInput(cref);

  while res loop
    node := ComponentRef.node(cref);
    res := (inside or not InstNode.isProtected(node)) and
           not Component.isExpandableConnector(InstNode.component(node));
    cref := ComponentRef.rest(cref);

    if not ComponentRef.isCref(cref) or not InstNode.isConnector(ComponentRef.node(cref)) then
      return;
    end if;
  end while;
end isSignalSource;

function generatePotentialEquations
  "Generating the equations for a set of potential variables means equating all
   the components. For n components, this will give n-1 equations. For example,
   if the set contains the components X, Y.A and Z.B, the equations generated
   will be X = Y.A and X = Z.B."
  input list<Connector> elements;
  output list<Equation> equations;
  input output UnorderedSet<ComponentRef> connectedLocalIOs;
protected
  Connector c1;
algorithm
  c1 := listHead(elements);

  if Connector.variability(c1) >= Variability.DISCRETE then
    equations := list(makeEqualityEquation(c1.name, c1.source, c2.name, c2.source)
      for c2 in listRest(elements));
    // collect inputs and outputs that are inside in connections if --exposeLocalIOs > 0
    // strip array indices so that the variables will be found later
    if Flags.getConfigInt(Flags.EXPOSE_LOCAL_IOS) > 0 then
      for c in elements loop
        if (Connector.isInside(c) and (ComponentRef.isInput(c.name) or ComponentRef.isOutput(c.name))) then
          UnorderedSet.add(ComponentRef.stripSubscripts(c.name), connectedLocalIOs);
        end if;
      end for;
    end if;
  else
    // don't create asserts for empty arrays
    if Type.isEmptyArray(c1.ty) then
      equations := {};
    else
      equations := list(makeEqualityAssert(c1.name, c1.source, c2.name, c2.source)
        for c2 in listRest(elements));
    end if;
  end if;
end generatePotentialEquations;

//function generatePotentialEquationsOrdered
//  "Like generatePotentialEquations, but orders the connectors with
//   shouldFlipPotentialEquation."
//  input list<Connector> elements;
//  output list<Equation> equations = {};
//protected
//  partial function eqFunc
//    input ComponentRef lhsCref;
//    input DAE.ElementSource lhsSource;
//    input ComponentRef rhsCref;
//    input DAE.ElementSource rhsSource;
//    output Equation eq;
//  end eqFunc;
//
//  Connector c1;
//  ComponentRef cr1, cr2;
//  DAE.ElementSource source;
//  eqFunc eqfunc;
//algorithm
//  if listEmpty(elements) then
//    return;
//  end if;
//
//  c1 := listHead(elements);
//  eqfunc := if Connector.variability(c1) > Variability.PARAMETER then
//    makeEqualityEquation else makeEqualityAssert;
//
//  cr1 := c1.name;
//
//  for c2 in listRest(elements) loop
//    cr2 := c2.name;
//    (cr1, cr2) := Util.swap(shouldFlipPotentialEquation(cr1, c1.source), cr1, cr2);
//    equations := eqfunc(cr1, c2.source, cr2, c2.source) :: equations;
//    c1 := c2;
//    cr1 := cr2;
//  end for;
//end generatePotentialEquationsOrdered;

function makeEqualityEquation
  input ComponentRef lhsCref;
  input DAE.ElementSource lhsSource;
  input ComponentRef rhsCref;
  input DAE.ElementSource rhsSource;
  output Equation equalityEq;
protected
  DAE.ElementSource source;
algorithm
  source := ElementSource.mergeSources(lhsSource, rhsSource);
  //source := ElementSource.addElementSourceConnect(source, (lhsCref, rhsCref));
  equalityEq := Equation.makeCrefEquality(lhsCref, rhsCref, InstNode.EMPTY_NODE(), source);
end makeEqualityEquation;

function makeEqualityAssert
  input ComponentRef lhsCref;
  input DAE.ElementSource lhsSource;
  input ComponentRef rhsCref;
  input DAE.ElementSource rhsSource;
  output Equation equalityAssert;
protected
  DAE.ElementSource source;
  Expression lhs_exp, rhs_exp, exp;
  Type ty, elem_ty;
  list<InstNode> iterators = {};
  list<Expression> ranges = {};
  list<Subscript> subs;
algorithm
  source := ElementSource.mergeSources(lhsSource, rhsSource);
  //source := ElementSource.addElementSourceConnect(source, (lhsCref, rhsCref));

  ty := ComponentRef.getSubscriptedType(lhsCref);

  // if the type is array, get subscripts and add them to the cref
  // use the iterators and ranges later to generate the for loop
  if Type.isArray(ty) then
    (iterators, ranges, subs) := Flatten.makeIterators(lhsCref, Type.arrayDims(ty));
    subs := listReverseInPlace(subs);
    lhs_exp := Expression.fromCref(ComponentRef.mergeSubscripts(subs, lhsCref));
    rhs_exp := Expression.fromCref(ComponentRef.mergeSubscripts(subs, rhsCref));
  else
    lhs_exp := Expression.fromCref(lhsCref);
    rhs_exp := Expression.fromCref(rhsCref);
  end if;

  elem_ty := Type.arrayElementType(ty);
  if Type.isReal(elem_ty) then
    // Modelica doesn't allow == for Reals, so to keep the flat Modelica
    // somewhat valid we use 'abs(lhs - rhs) <= 0' instead.
    exp := Expression.BINARY(lhs_exp, Operator.makeSub(elem_ty), rhs_exp);
    exp := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.ABS_REAL, {exp}, Expression.variability(exp), Purity.PURE));
    exp := Expression.RELATION(exp, Operator.makeLessEq(elem_ty), Expression.REAL(0.0), -1);
  else
    // For any other type, generate assertion for 'lhs == rhs'.
    exp := Expression.RELATION(lhs_exp, Operator.makeEqual(elem_ty), rhs_exp, -1);
  end if;

  equalityAssert := Equation.ASSERT(exp, EQ_ASSERT_STR, NFBuiltin.ASSERTIONLEVEL_ERROR, NFInstNode.NO_SCOPE, source);

  // wrap the equation in for loop if necessary
  while not listEmpty(iterators) loop
    equalityAssert := Equation.FOR(listHead(iterators), SOME(listHead(ranges)), {equalityAssert}, NFInstNode.NO_SCOPE, source);
    iterators := listRest(iterators);
    ranges := listRest(ranges);
  end while;
end makeEqualityAssert;

//protected function shouldFlipPotentialEquation
//  "If the flag +orderConnections=false is used, then we should keep the order of
//   the connector elements as they occur in the connection (if possible). In that
//   case we check if the cref of the first argument to the first connection
//   stored in the element source is a prefix of the connector element cref. If
//   it isn't, indicate that we should flip the generated equation."
//  input DAE.ComponentRef lhsCref;
//  input DAE.ElementSource lhsSource;
//  output Boolean shouldFlip;
//algorithm
//  shouldFlip := match lhsSource
//    local
//      DAE.ComponentRef lhs;
//
//    case DAE.SOURCE(connectEquationOptLst = (lhs, _) :: _)
//      then not ComponentReferenceBasics.crefPrefixOf(lhs, lhsCref);
//
//    else false;
//  end match;
//end shouldFlipPotentialEquation;

function generateFlowEquations
  input list<Connector> elements;
  output list<Equation> equations;
protected
  Connector c;
  list<Connector> c_rest;
  DAE.ElementSource src;
  Expression sum;
  list<Expression> terms;
  list<InstNode> iterators = {};
  list<Expression> ranges = {};
  list<Subscript> subs = {};
algorithm
  c :: c_rest := elements;
  src := c.source;

  if Connector.isArray(c) then
    (iterators, ranges, subs) := Flatten.makeIterators(c.name, Type.arrayDims(c.ty));
    subs := listReverseInPlace(subs);
    c :: c_rest := list(Connector.addSubscripts(subs, e) for e in elements);
  end if;

  if listEmpty(c_rest) then
    sum := Expression.fromCref(c.name);
  else
    terms := {makeFlowExp(c)};

    for e in c_rest loop
      terms := makeFlowExp(e)::terms;
      src := ElementSource.mergeSources(src, e.source);
    end for;

    sum := Expression.MULTARY(listReverseInPlace(terms), {}, Operator.makeAdd(Type.REAL()));
  end if;

  equations := {Equation.makeEquality(sum, Expression.REAL(0.0), Type.arrayElementType(c.ty), src)};

  while not listEmpty(iterators) loop
    equations := {Equation.FOR(listHead(iterators), SOME(listHead(ranges)), equations, NFInstNode.NO_SCOPE, src)};
    iterators := listRest(iterators);
    ranges := listRest(ranges);
  end while;
end generateFlowEquations;

function isTopLevelConnectorElement
  "Returns true if the cref is an element of a connector declared in the top-level
   model, e.g. p.i or p.a.i where p is a connector of the model being translated."
  input ComponentRef cref;
  output Boolean res;
algorithm
  res := match ComponentRef.toListReverse(cref, includeScope = false)
    local
      ComponentRef first;
    case first :: _ :: _ then InstNode.isConnector(ComponentRef.node(first));
    else false;
  end match;
end isTopLevelConnectorElement;

function isOpenTopLevelFlow
  "Returns true if the flow set is a scalar flow variable of a top-level connector
   on its own, i.e. the one that gets flow = 0 because nothing outside connects it."
  input list<Connector> set;
  output Boolean res;
algorithm
  res := match set
    local
      Connector c;
    case {c} then not Connector.isArray(c) and isTopLevelConnectorElement(c.name);
    else false;
  end match;
end isOpenTopLevelFlow;

function collectTopLevelPotentials
  "Maps each top-level connector (the prefix of its elements) to its Real
   potential variables, in declaration order."
  input UnorderedMap<ComponentRef, Variable> variables;
  output UnorderedMap<ComponentRef, list<Expression>> potentials;
protected
  ComponentRef connector_cref;
algorithm
  potentials := UnorderedMap.new<ExpressionList>(ComponentRef.hash, ComponentRef.isEqual);

  for v in listReverse(UnorderedMap.valueList(variables)) loop
    if Variable.isPotential(v) and Type.isReal(v.ty) and isTopLevelConnectorElement(v.name) then
      connector_cref := ComponentRef.rest(v.name);
      UnorderedMap.add(connector_cref, Expression.fromCref(v.name) ::
        UnorderedMap.getOrDefault(connector_cref, potentials, {}), potentials);
    end if;
  end for;
end collectTopLevelPotentials;

function generateConnectorResidual
  "Generates 0 = OpenModelica.Internal.connectorResidual(flow, {potentials}, \"flow\") for a
   flow variable of a top-level connector, the placeholder --fmuAcausalComponent
   generates instead of flow = 0 (see connectorResidual)."
  input Connector element;
  input UnorderedMap<ComponentRef, list<Expression>> potentials;
  output list<Equation> equations;
  input output Option<Function> residualFn "Looked up on the first call.";
protected
  Function fn;
  Expression flow_exp, pots, call;
  list<Expression> pot_expl;
algorithm
  fn := match residualFn
    case SOME(fn) then fn;
    else lookupInternalFunction("connectorResidual", element.name);
  end match;
  residualFn := SOME(fn);

  flow_exp := Expression.fromCref(element.name);
  pot_expl := UnorderedMap.getOrDefault(ComponentRef.rest(element.name), potentials, {});
  pots := Expression.makeArray(Type.liftArrayLeft(Type.REAL(), NFDimension.fromInteger(listLength(pot_expl))),
    listArray(pot_expl));
  call := Expression.CALL(Call.makeTypedCall(fn,
    {flow_exp, pots, Expression.STRING(ComponentRef.toString(element.name))}, Variability.CONTINUOUS, Purity.PURE));
  equations := {Equation.makeEquality(Expression.REAL(0.0), call, Type.REAL(), element.source)};
end generateConnectorResidual;

public
function generateInStreamResiduals
  "Generates, for --fmuAcausalComponent, a variable for inStream of each scalar
   stream variable of a top-level connector, and the placeholder residual
   0 = OpenModelica.Internal.inStreamResidual(inStream_var, stream, \"stream\"), which
   still means inStream(stream) = stream, the inStream of an unconnected
   connector. An importer that connects the component replaces the residual by
   the mixing rule of the connection set, computed from the other members."
  input list<Variable> variables;
  output list<Variable> inStreamVariables = {};
  output list<Equation> equations = {};
protected
  Option<Function> residual_fn = NONE();
  Function fn;
  Variable instream_var;
  Attributes attrs;
  Expression call;
algorithm
  for var in variables loop
    if Variable.isStream(var) and Type.isReal(Type.arrayElementType(var.ty)) and isTopLevelConnectorElement(var.name) then
      fn := match residual_fn
        case SOME(fn) then fn;
        else lookupInternalFunction("inStreamResidual", var.name);
      end match;
      residual_fn := SOME(fn);

      // One variable per scalar: the name of an element holds its subscripts.
      for v in Scalarize.scalarizeVariable(var, {}, true) loop
        // Keep the type attributes (start, nominal, unit, ...) of the stream
        // variable, since inStream gives a value of the same quantity.
        instream_var := v;
        instream_var.name := inStreamVariableCref(v.name);
        instream_var.binding := Binding.UNBOUND();
        attrs := instream_var.attributes;
        attrs.connectorType := ConnectorType.NON_CONNECTOR;
        instream_var.attributes := attrs;
        instream_var.children := {};
        inStreamVariables := instream_var :: inStreamVariables;

        call := Expression.CALL(Call.makeTypedCall(fn,
          {Expression.fromCref(instream_var.name), Expression.fromCref(v.name),
           Expression.STRING(ComponentRef.toString(v.name))}, Variability.CONTINUOUS, Purity.PURE));
        equations := Equation.makeEquality(Expression.REAL(0.0), call, Type.REAL(),
          ElementSource.createElementSource(v.info)) :: equations;
      end for;
    end if;
  end for;

  inStreamVariables := listReverseInPlace(inStreamVariables);
  equations := listReverseInPlace(equations);
end generateInStreamResiduals;

protected
function inStreamVariableCref
  "The variable --fmuAcausalComponent generates for inStream of a stream variable
   of a top-level connector: the quoted identifier 'inStream(port.h_outflow)'."
  input ComponentRef streamCref;
  output ComponentRef cref;
algorithm
  cref := ComponentRef.prefixCref(
    InstNode.NAME_NODE(Util.makeQuotedIdentifier("inStream(" + ComponentRef.toString(streamCref) + ")")),
    Type.REAL(), {}, ComponentRef.EMPTY());
end inStreamVariableCref;

function lookupInternalFunction
  "Looks up and types the function OpenModelica.Internal.<name> from the top
   scope of the given cref."
  input String name;
  input ComponentRef scopeCref;
  output Function fn;
protected
  ComponentRef fn_ref;
  InstNode fn_node;
algorithm
  fn_ref := Function.lookupFunction(
    Absyn.CREF_QUAL("OpenModelica", {}, Absyn.CREF_QUAL("Internal", {}, Absyn.CREF_IDENT(name, {}))),
    InstNode.topScope(ComponentRef.node(scopeCref)), NFInstContext.EQUATION, Absyn.dummyInfo);
  (_, fn_node) := Function.instFunctionRef(fn_ref, NFInstContext.EQUATION, Absyn.dummyInfo);
  {fn} := Function.typeNodeCache(fn_node);
end lookupInternalFunction;

function makeFlowExp
  "Creates an expression from a connector element, which is the element itself
   if it's an inside connector, or the element negated if it's outside."
  input Connector element;
  output Expression exp;
protected
  Face face;
algorithm
  exp := Expression.fromCref(element.name);

  // TODO: Remove unnecessary variable 'face' once #4502 is fixed.
  face := element.face;
  if face == Face.OUTSIDE then
    exp := Expression.UNARY(Operator.makeUMinus(Type.REAL()), exp);
  end if;
end makeFlowExp;

function generateStreamEquations
  "Generates the equations for a stream connection set."
  input list<Connector> elements;
  input Expression flowThreshold;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output list<Equation> equations;
protected
  ComponentRef cr1, cr2;
  DAE.ElementSource src, src1, src2;
  Expression cref1, cref2, e1, e2;
  list<Connector> inside, outside;
algorithm
  (outside, inside) := List.splitOnTrue(elements, Connector.isOutside);

  // The limits of the flows are not relevant for one inside and one outside
  // connector, see MLS 3.7, section 15.2.
  if listLength(inside) <> 1 or listLength(outside) <> 1 then
    inside := list(s for s guard not isNoFlowInside(s, variables, NONE()) in inside);
  end if;

  equations := match (inside, outside)
    // Unconnected stream connector, do nothing.
    case ({_}, {}) then {};

    // Both inside, do nothing.
    case ({_, _}, {}) then {};

    // Both outside:
    // cr1 = inStream(cr2);
    // cr2 = inStream(cr1);
    case ({}, {Connector.CONNECTOR(name = cr1, source = src1),
               Connector.CONNECTOR(name = cr2, source = src2)})
      algorithm
        cref1 := Expression.fromCref(cr1);
        cref2 := Expression.fromCref(cr2);
        e1 := makeInStreamCall(cref2);
        e2 := makeInStreamCall(cref1);
        src := ElementSource.mergeSources(src1, src2);
      then
        {Equation.makeEquality(cref1, e1, Type.REAL(), src),
         Equation.makeEquality(cref2, e2, Type.REAL(), src)};

    // One inside, one outside:
    // cr1 = cr2;
    case ({Connector.CONNECTOR(name = cr1, source = src1)},
          {Connector.CONNECTOR(name = cr2, source = src2)})
      algorithm
        src := ElementSource.mergeSources(src1, src2);
      then
        {Equation.makeCrefEquality(cr1, cr2, InstNode.EMPTY_NODE(), src)};

    // The general case with N inside connectors and M outside:
    else streamEquationGeneral(outside, inside, flowThreshold, sets, setsArray, variables, replacements);

  end match;
end generateStreamEquations;

function streamEquationGeneral
  "Generates an equation for an outside stream connector element."
  input list<Connector> outsideElements;
  input list<Connector> insideElements;
  input Expression flowThreshold;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output list<Equation> equations = {};
protected
  list<Connector> reduced_outside, outside, inside;
  Expression cref_exp, res;
  DAE.ElementSource src;
algorithm
  reduced_outside := list(s for s guard not isNoFlowOutside(s, variables, NONE()) in outsideElements);

  for e in outsideElements loop
    cref_exp := Expression.fromCref(e.name);
    outside := e :: removeStreamSetElement(e.name, reduced_outside);
    (outside, inside) := List.splitOnTrue(
      removeUnconnected(listAppend(outside, insideElements), e.name, sets, setsArray), Connector.isOutside);
    outside := removeStreamSetElement(e.name, outside);
    res := streamSumEquationExp(outside, inside, flowThreshold, Expression.INTEGER(0), variables, replacements);
    src := ElementSource.addAdditionalComment(e.source, " equation generated from stream connection");
    equations := Equation.makeEquality(cref_exp, res, Type.REAL(), src) :: equations;
  end for;
end streamEquationGeneral;

function streamSumEquationExp
  "Generates the sum expression used by stream connector equations, given M
  outside connectors and N inside connectors:

    (sum(max(-flow_exp[i], eps) * stream_exp[i] for i in N) +
     sum(max( flow_exp[i], eps) * inStream(stream_exp[i]) for i in M)) /
    (sum(max(-flow_exp[i], eps) for i in N) +
     sum(max( flow_exp[i], eps) for i in M))

  where eps = inFlowThreshold.
  "
  input list<Connector> outsideElements;
  input list<Connector> insideElements;
  input Expression flowThreshold;
  input Expression fallback;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression sumExp;
protected
  Expression outside_sum1, outside_sum2, inside_sum1, inside_sum2;
  list<Boolean> outside_non_negative, inside_non_negative;
algorithm
  (outside_non_negative, inside_non_negative) := setRequiresPositiveMax(outsideElements, insideElements, variables, replacements);

  sumExp := match (outsideElements, insideElements)
    case ({}, {}) then fallback;

    // Only one connector where the fluid can come from.
    case ({}, {_}) then Expression.fromCref(Connector.name(listHead(insideElements)));
    case ({_}, {}) then makeInStreamCall(Expression.fromCref(Connector.name(listHead(outsideElements))));

    case ({}, _)
      algorithm
        // No outside components.
        inside_sum1 := sumMap(insideElements, sumInside1, flowThreshold, inside_non_negative, variables);
        inside_sum2 := sumMap(insideElements, sumInside2, flowThreshold, inside_non_negative, variables);
        sumExp := Expression.BINARY(inside_sum1, Operator.makeDiv(Type.REAL()), inside_sum2);
      then makeInStreamDivCall(sumExp, fallback);

    case (_, {})
      algorithm
        // No inside components.
        outside_sum1 := sumMap(outsideElements, sumOutside1, flowThreshold, outside_non_negative, variables);
        outside_sum2 := sumMap(outsideElements, sumOutside2, flowThreshold, outside_non_negative, variables);
        sumExp := Expression.BINARY(outside_sum1, Operator.makeDiv(Type.REAL()), outside_sum2);
      then makeInStreamDivCall(sumExp, fallback);

    else
      algorithm
        // Both outside and inside components.
        outside_sum1 := sumMap(outsideElements, sumOutside1, flowThreshold, outside_non_negative, variables);
        outside_sum2 := sumMap(outsideElements, sumOutside2, flowThreshold, outside_non_negative, variables);
        inside_sum1 := sumMap(insideElements, sumInside1, flowThreshold, inside_non_negative, variables);
        inside_sum2 := sumMap(insideElements, sumInside2, flowThreshold, inside_non_negative, variables);
        sumExp := Expression.BINARY(
          Expression.BINARY(outside_sum1, Operator.makeAdd(Type.REAL()), inside_sum1),
          Operator.makeDiv(Type.REAL()),
          Expression.BINARY(outside_sum2, Operator.makeAdd(Type.REAL()), inside_sum2));
      then makeInStreamDivCall(sumExp, fallback);
  end match;
end streamSumEquationExp;

function setRequiresPositiveMax
  "Returns whether the flow variable for each outside/inside connector needs to
   be wrapped in positiveMax or not when generating stream connector equations.
   An inside (outside) flow variable does not need to be wrapped in positiveMax
   if it has max <= 0 (min >= 0) or is set to a constant value < 0 (> 0), and
   at least one flow variable in the set has max < 0 (min > 0) or is set to a
   constant value that is < 0 (> 0)."
  input list<Connector> outsideElements;
  input list<Connector> insideElements;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output list<Boolean> outsidePositiveMax = {};
  output list<Boolean> insidePositiveMax = {};
protected
  Boolean positive_flow, non_negative_flow, any_positive_flow = false;
algorithm
  for c in outsideElements loop
    (positive_flow, non_negative_flow) := hasFlowOutside(c, variables, replacements);
    any_positive_flow := any_positive_flow or positive_flow;
    outsidePositiveMax := not non_negative_flow :: outsidePositiveMax;
  end for;

  for c in insideElements loop
    (positive_flow, non_negative_flow) := hasFlowInside(c, variables, replacements);
    any_positive_flow := any_positive_flow or positive_flow;
    insidePositiveMax := not non_negative_flow :: insidePositiveMax;
  end for;

  if any_positive_flow then
    // Return the lists if at least one connector has positive flow.
    outsidePositiveMax := listReverseInPlace(outsidePositiveMax);
    insidePositiveMax := listReverseInPlace(insidePositiveMax);
  else
    // Otherwise, every connector needs to be wrapped in positiveMax.
    outsidePositiveMax := list(true for c in outsideElements);
    insidePositiveMax := list(true for c in insideElements);
  end if;
end setRequiresPositiveMax;

function hasFlowOutside
  input Connector conn;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean positiveFlow;
  output Boolean nonNegativeFlow;
algorithm
  (positiveFlow, nonNegativeFlow) := hasFlow(conn, true, variables, replacements);
end hasFlowOutside;

function hasFlowInside
  input Connector conn;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean positiveFlow;
  output Boolean nonNegativeFlow;
algorithm
  (positiveFlow, nonNegativeFlow) := hasFlow(conn, true, variables, replacements);
end hasFlowInside;

function hasFlow
  "Returns whether the flow variable of an inside (outside) connector has
   positive and/or non-negative flow."
  input Connector conn;
  input Boolean isInside;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean positiveFlow = false;
  output Boolean nonNegativeFlow = false;
protected
  Option<Expression> oexp;
  Expression exp;
  Variability var;
  Variable v;
  Boolean is_inside = isInside, negated;
algorithm
  (v, negated) := lookupFlowVarInConnector(conn, variables, replacements);

  if negated then
    is_inside := not is_inside;
  end if;

  oexp := lookupAttrInVar(if is_inside then "max" else "min", v);

  if isSome(oexp) then
    exp := evaluateAttribute(Util.getOption(oexp));

    if is_inside then
      positiveFlow := Expression.isNegative(exp);        // positive flow     if max < 0
      nonNegativeFlow := Expression.isNonPositive(exp);  // non-negative flow if max <= 0
    else
      positiveFlow := Expression.isPositive(exp);        // positive flow     if min > 0
      nonNegativeFlow := Expression.isNonNegative(exp);  // non-negative flow if min >= 0
    end if;
  end if;

  // Check the binding too if the min/max is inconclusive.
  if not positiveFlow then
    oexp := Binding.getExpOpt(v.binding);
    // Positive flow if binding < 0 if inside, > 0 if outside.
    positiveFlow := Util.applyOptionOrDefault(oexp,
      if is_inside then Expression.isNegative else Expression.isPositive, false);
    // Non-negative flow if either the binding or min/max indicates it.
    nonNegativeFlow := nonNegativeFlow or positiveFlow;
  end if;
end hasFlow;

function sumMap
  "Creates a sum expression by applying the given function on the list of
  elements and summing up the resulting expressions."
  input list<Connector> elements;
  input FuncType func;
  input Expression flowThreshold;
  input list<Boolean> needsPositiveMax;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression exp;

  partial function FuncType
    input Connector element;
    input Expression flowThreshold;
    input Boolean needsPositiveMax;
    input UnorderedMap<ComponentRef, Variable> variables;
    output Expression exp;
  end FuncType;
protected
  Boolean needs_positive_max;
  list<Boolean> needs_positive_max_rest;
algorithm
  needs_positive_max :: needs_positive_max_rest := needsPositiveMax;
  exp := func(listHead(elements), flowThreshold, needs_positive_max, variables);
  for e in listRest(elements) loop
    needs_positive_max :: needs_positive_max_rest := needs_positive_max_rest;
    exp := Expression.BINARY(func(e, flowThreshold, needs_positive_max, variables), Operator.makeAdd(Type.REAL()), exp);
  end for;
end sumMap;

function streamFlowExp
  "Returns the stream and flow component in a stream set element as expressions."
  input Connector element;
  output Expression streamExp;
  output Expression flowExp;
protected
  ComponentRef stream_cr;
algorithm
  stream_cr := Connector.name(element);
  streamExp := Expression.fromCref(stream_cr);
  flowExp := Expression.fromCref(associatedFlowCref(stream_cr));
end streamFlowExp;

function flowExp
  "Returns the flow component in a stream set element as an expression."
  input Connector element;
  output Expression flowExp;
protected
  ComponentRef flow_cr;
algorithm
  flow_cr := associatedFlowCref(Connector.name(element));
  flowExp := Expression.fromCref(flow_cr);
end flowExp;

function sumOutside1
  "Helper function to streamSumEquationExp. Returns the expression
    max(flow_exp, eps) * inStream(stream_exp)
   given a stream set element."
  input Connector element;
  input Expression flowThreshold;
  input Boolean needsPositiveMax;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression exp;
protected
  Expression stream_exp, flow_exp;
algorithm
  (stream_exp, flow_exp) := streamFlowExp(element);

  if needsPositiveMax then
    flow_exp := makePositiveMaxCall(flow_exp, element, flowThreshold, variables);
  end if;

  exp := Expression.BINARY(flow_exp, Operator.makeMul(Type.REAL()), makeInStreamCall(stream_exp));
end sumOutside1;

function sumInside1
  "Helper function to streamSumEquationExp. Returns the expression
    max(-flow_exp, eps) * stream_exp
   given a stream set element."
  input Connector element;
  input Expression flowThreshold;
  input Boolean needsPositiveMax;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression exp;
protected
  Expression stream_exp, flow_exp;
algorithm
  (stream_exp, flow_exp) := streamFlowExp(element);
  flow_exp := Expression.UNARY(Operator.makeUMinus(Type.REAL()), flow_exp);

  if needsPositiveMax then
    flow_exp := makePositiveMaxCall(flow_exp, element, flowThreshold, variables);
  end if;

  exp := Expression.BINARY(flow_exp, Operator.makeMul(Type.REAL()), stream_exp);
end sumInside1;

function sumOutside2
  "Helper function to streamSumEquationExp. Returns the expression
    max(flow_exp, eps)
   given a stream set element."
  input Connector element;
  input Expression flowThreshold;
  input Boolean needsPositiveMax;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression exp;
algorithm
  exp := flowExp(element);

  if needsPositiveMax then
    exp := makePositiveMaxCall(exp, element, flowThreshold, variables);
  end if;
end sumOutside2;

function sumInside2
  "Helper function to streamSumEquationExp. Returns the expression
    max(-flow_exp, eps)
   given a stream set element."
  input Connector element;
  input Expression flowThreshold;
  input Boolean needsPositiveMax;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression exp;
algorithm
  exp := flowExp(element);
  exp := Expression.UNARY(Operator.makeUMinus(Type.REAL()), exp);

  if needsPositiveMax then
    exp := makePositiveMaxCall(exp, element, flowThreshold, variables);
  end if;
end sumInside2;

function makeInStreamCall
  "Creates an inStream call expression."
  input Expression streamExp;
  output Expression inStreamCall;
  annotation(__OpenModelica_EarlyInline = true);
algorithm
  inStreamCall := Expression.CALL(Call.makeTypedCall(
    NFBuiltinFuncs.IN_STREAM, {streamExp}, Expression.variability(streamExp), Purity.PURE));
end makeInStreamCall;

function makePositiveMaxCall
  "Generates a max(flow_exp, eps) call."
  input Expression flowExp;
  input Connector element;
  input Expression flowThreshold;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Expression positiveMaxCall;
protected
  ComponentRef flow_name;
  Option<Expression> nominal_oexp;
  Expression nominal_exp, flow_threshold;
  InstNode fn_node;
  Function fn;
algorithm
  flow_name := associatedFlowCref(Connector.name(element));
  nominal_oexp := lookupVarAttr(flow_name, "nominal", variables);

  if isSome(nominal_oexp) then
    SOME(nominal_exp) := nominal_oexp;
    flow_threshold := Expression.BINARY(flowThreshold, Operator.makeMul(Type.REAL()), nominal_exp);
  else
    flow_threshold := flowThreshold;
  end if;

  if Flags.getConfigBool(Flags.BASE_MODELICA) then
    fn_node := Class.lookupElement("$OMC$PositiveMax",
      InstNode.getClass(InstNode.topScope(ComponentRef.node(flow_name))));
    fn_node := Function.instFunctionNode(fn_node, NFInstContext.NO_CONTEXT, Absyn.dummyInfo);
    {fn} := Function.typeNodeCache(fn_node);
    positiveMaxCall := Expression.CALL(Call.makeTypedCall(fn,
      {flowExp, flow_threshold}, Connector.variability(element), Purity.PURE));
  else
    positiveMaxCall := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.POSITIVE_MAX_REAL,
      {flowExp, flow_threshold}, Connector.variability(element), Purity.PURE));
  end if;

  setGlobalRoot(Global.isInStream, SOME(true));
end makePositiveMaxCall;

function makeInStreamDivCall
  "Generates the call `inStreamDiv(sum_exp, fallback)`. This is a wrapper around
  `sum_exp = streamSumEquationExp`, which is removed in the backend once all
  calls to `positiveMax` can be simplified. If they are all zero this call is
  reduced to `fallback`, otherwise it is `sum_exp`."
  input Expression sum_exp;
  input Expression fallback;
  output Expression inStreamDivCall;
algorithm
  if Flags.getConfigBool(Flags.BASE_MODELICA) then
    // TODO maybe do the same as for `positiveMax`?
    inStreamDivCall := sum_exp;
  else
    inStreamDivCall := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.INSTREAM_DIV_REAL,
      {sum_exp, fallback}, Expression.variability(fallback), Purity.PURE));
  end if;
end makeInStreamDivCall;

function isStreamCall
  input Expression exp;
  output Boolean streamCall;
algorithm
  streamCall := match exp
    local
      String name;

    case Expression.CALL()
      then match Function.name(Call.typedFunction(exp.call))
        case Absyn.IDENT("inStream") then true;
        case Absyn.IDENT("actualStream") then true;
        else false;
      end match;

    else false;
  end match;
end isStreamCall;

function evaluateOperatorReductionExp
  input Expression exp;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression evalExp;
protected
  Call call;
  Function fn;
  Type ty;
  Expression arg, iter_exp;
  list<tuple<InstNode, Expression>> iters = {};
  InstNode iter_node;
  list<Expression> elems;
algorithm
  evalExp := match exp
    case Expression.CALL(call = call as Call.TYPED_REDUCTION())
      algorithm
        ty := Expression.typeOf(call.exp);

        for iter in call.iters loop
          (iter_node, iter_exp) := iter;

          if Component.variability(InstNode.component(iter_node)) > Variability.PARAMETER then
            print("Iteration range in reduction containing connector operator calls must be a parameter expression.");
            fail();
          end if;

          iter_exp := Ceval.evalExp(iter_exp);
          ty := Type.liftArrayLeftList(ty, Type.arrayDims(Expression.typeOf(iter_exp)));
          iters := (iter_node, iter_exp) :: iters;
        end for;

        iters := listReverseInPlace(iters);
        arg := ExpandExp.expandArrayConstructor(call.exp, ty, iters);
        elems := arrayConstructorElements(arg, listLength(iters));
      then
        // sum of an array expression is element-wise, unlike the sum function.
        if Type.isArray(Expression.typeOf(call.exp)) and
           AbsynUtil.pathString(Function.name(call.fn)) == "sum" and
           not listEmpty(elems) then
          List.reduce(elems, function makeArrayAdd(ty = call.ty))
        else
          Expression.CALL(Call.makeTypedCall(call.fn, {arg}, call.var, Purity.PURE, call.ty));

  end match;

  evalExp := evaluateOperators(evalExp, sets, setsArray, variables, ctable, replacements);
end evaluateOperatorReductionExp;

function arrayConstructorElements
  "Returns the elements of an expanded array constructor with the given number
   of iterators, i.e. the elements at that depth of the nested arrays."
  input Expression exp;
  input Integer depth;
  output list<Expression> elements;
algorithm
  if depth == 0 then
    elements := {exp};
  else
    elements := List.flatten(list(arrayConstructorElements(e, depth - 1)
      for e in Expression.arrayElementList(exp)));
  end if;
end arrayConstructorElements;

function makeArrayAdd
  input Expression exp1;
  input Expression exp2;
  input Type ty;
  output Expression exp = Expression.BINARY(exp1, Operator.makeAdd(ty), exp2);
end makeArrayAdd;

function evaluateOperatorArrayConstructorExp
  input Expression exp;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression evalExp;
protected
  Boolean expanded;
algorithm
  (evalExp, expanded) := ExpandExp.expand(exp);

  if not expanded then
    Error.addInternalError(getInstanceName() +
      " failed to expand call containing stream operator: " +
      Expression.toString(exp), sourceInfo());
  end if;

  evalExp := evaluateOperators(evalExp, sets, setsArray, variables, ctable, replacements);
end evaluateOperatorArrayConstructorExp;

function evaluateInStream
  "Evaluates the inStream operator with the given cref as argument."
  input ComponentRef cref;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression exp;
protected
  Connector c;
  list<Connector> sl;
  Integer set;
  ComponentRef cr;
algorithm
  cr := ComponentRef.evaluateSubscripts(cref);
  c := Connector.CONNECTOR(cr, Type.UNKNOWN(), Face.INSIDE,
    ConnectorType.STREAM, DAE.emptyElementSource);

  try
    set := ConnectionSets.findSetArrayIndex(c, sets);
    sl := arrayGet(setsArray, set);
  else
    sl := {c};
  end try;

  exp := generateInStreamExp(cr, sl, sets, setsArray, variables, ctable, replacements,
    Flags.getConfigReal(Flags.FLOW_THRESHOLD));

  if isSome(replacements) then
    exp := StreamFlowAlias.applyReplacementsInExp(Util.getOption(replacements), exp);
  end if;
end evaluateInStream;

function generateInStreamExp
  "Helper function to evaluateInStream. Generates an expression for inStream
   given a connection set."
  input ComponentRef streamCref;
  input list<Connector> streams;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  input Real flowThreshold;
  output Expression exp;
protected
  list<Connector> reducedStreams, inside, outside;
  ComponentRef cr;
  Face f1, f2;
algorithm
  reducedStreams := list(s for s guard not isNoFlowMinMax(s, streamCref, variables, replacements) in streams);
  reducedStreams := removeUnconnected(reducedStreams, streamCref, sets, setsArray);

  exp := match reducedStreams
    // Unconnected stream connector:
    //   inStream(c) = c;
    // For separate compilation (translateResidualsDAE, -d=disableSingleFlowEq) we
    // keep inStream(c) unevaluated instead of collapsing it to c, so a component
    // that models both stream directions (allow flow reversal) does not end up
    // with a redundant equation pair (c1 = c2; c2 = c1). The deferred inStream is
    // resolved later when the component is coupled through its connectors.
    // With --fmuAcausalComponent, inStream of a top-level connector is the
    // variable generateInStreamResiduals generates for it, which an importer
    // computes from the connection set the component ends up in.
    case {Connector.CONNECTOR(face = Face.INSIDE)}
      guard Flags.getConfigBool(Flags.FMU_ACAUSAL_COMPONENT) and isTopLevelConnectorElement(streamCref)
      then Expression.fromCref(inStreamVariableCref(streamCref));

    case {Connector.CONNECTOR(face = Face.INSIDE)}
      then if Flags.isSet(Flags.DISABLE_SINGLE_FLOW_EQ)
           then makeInStreamCall(Expression.fromCref(streamCref))
           else Expression.fromCref(streamCref);

    // Two inside connected stream connectors:
    //   inStream(c1) = c2;
    //   inStream(c2) = c1;
    case {Connector.CONNECTOR(face = Face.INSIDE),
          Connector.CONNECTOR(face = Face.INSIDE)}
      algorithm
        {Connector.CONNECTOR(name = cr)} :=
          removeStreamSetElement(streamCref, reducedStreams);
      then
        Expression.fromCref(cr);

    // One inside, one outside connected stream connector:
    //   inStream(c1) = inStream(c2);
    case {Connector.CONNECTOR(face = f1),
          Connector.CONNECTOR(face = f2)} guard f1 <> f2
      algorithm
        {Connector.CONNECTOR(name = cr)} :=
          removeStreamSetElement(streamCref, reducedStreams);
      then
        evaluateInStream(cr, sets, setsArray, variables, ctable, replacements);

    // The general case:
    else
      algorithm
        (outside, inside) := List.splitOnTrue(reducedStreams, Connector.isOutside);
        inside := removeStreamSetElement(streamCref, inside);
        exp := streamSumEquationExp(outside, inside, Expression.REAL(flowThreshold), Expression.fromCref(streamCref), variables, replacements);
        // Evaluate any inStream calls that were generated.
        exp := evaluateOperators(exp, sets, setsArray, variables, ctable, replacements);
      then
        exp;

  end match;
end generateInStreamExp;

function isNoFlowMinMax
  "Returns true if the given flow attribute of a connector is zero."
  input Connector conn;
  input ComponentRef streamCref;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean noFlow;
algorithm
  if ComponentRef.isEqual(streamCref, conn.name) then
    noFlow := false;
  elseif Connector.isOutside(conn) then
    noFlow := isNoFlowOutside(conn, variables, replacements);
  else
    noFlow := isNoFlowInside(conn, variables, replacements);
  end if;
end isNoFlowMinMax;

function isNoFlowOutside
  "Returns true if the given outside stream connector has no flow, which occurs
   when its max attribute <= 0."
  input Connector conn;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean noFlow;
algorithm
  noFlow := isNoFlow(conn, false, variables, replacements);
end isNoFlowOutside;

function removeUnconnected
  "Removes the outside connectors that nothing is connected to from outside, except
   for the given one. Their flow is zero, so nothing comes from them. If no other
   connector remains, all flows are zero and the connectors are kept."
  input list<Connector> connectors;
  input ComponentRef streamCref;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  output list<Connector> outConnectors = connectors;
protected
  list<Connector> connected;
algorithm
  if listLength(connectors) > 2 then
    connected := list(c for c guard Connector.isInside(c) or ComponentRef.isEqual(c.name, streamCref) or
      not isUnconnectedOutside(c, sets, setsArray) in connectors);

    if listLength(connected) > 1 then
      outConnectors := connected;
    end if;
  end if;
end removeUnconnected;

function isUnconnectedOutside
  "Returns true if the component of an outside connector has no other connections
   to it, e.g. because it's protected. Its flow is zero then."
  input Connector conn;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  output Boolean unconnected;
protected
  Connector inside_conn;
algorithm
  // The flow is not known to be zero for separate compilation.
  if Flags.isSet(Flags.DISABLE_SINGLE_FLOW_EQ) then
    unconnected := false;
    return;
  end if;

  inside_conn := Connector.CONNECTOR(conn.name, conn.ty, Face.INSIDE, conn.cty, conn.source);

  try
    unconnected := listLength(arrayGet(setsArray, ConnectionSets.findSetArrayIndex(inside_conn, sets))) == 1;
  else
    unconnected := true;
  end try;
end isUnconnectedOutside;

function isNoFlowInside
  "Returns true if the given inside stream connector has no flow, which occurs
   when its min attribute >= 0."
  input Connector conn;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean noFlow;
algorithm
  noFlow := isNoFlow(conn, true, variables, replacements);
end isNoFlowInside;

function isNoFlow
  "Returns true if a given stream connector has no flow."
  input Connector element;
  input Boolean isInside;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Boolean noFlow;
protected
  Option<Expression> attr_oexp;
  Expression attr_exp;
  Variable v;
  Boolean is_inside = isInside, negated;
algorithm
  (v, negated) := lookupFlowVarInConnector(element, variables, replacements);

  // Flip the inside/outside of the connector if the flow variable was replaced
  // with a negative alias, i.e. flow = -alias.
  if negated then
    is_inside := not is_inside;
  end if;

  // Check for min >= 0 if it's an inside connector and max <= 0 if it's an outside.
  attr_oexp := lookupAttrInVar(if is_inside then "min" else "max", v);

  if isSome(attr_oexp) then
    attr_exp := evaluateAttribute(Util.getOption(attr_oexp));
    noFlow := if is_inside then Expression.isNonNegative(attr_exp) else Expression.isNonPositive(attr_exp);
  else
    // If the variable doesn't have a min/max, check if it has a binding equation equal to zero instead.
    noFlow := Util.applyOptionOrDefault(Binding.getExpOpt(v.binding), Expression.isZero, false);
  end if;
end isNoFlow;

function evaluateAttribute
  input output Expression exp;
protected
  Variability var;
algorithm
  var := Expression.variability(exp);

  if var == Variability.PARAMETER and not Structural.isExpressionNotFixed(exp) then
    Structural.markExp(exp);
    var := Variability.STRUCTURAL_PARAMETER;
  end if;

  if var <= Variability.STRUCTURAL_PARAMETER then
    exp := Ceval.evalExp(exp);
  end if;
end evaluateAttribute;

protected function evaluateActualStream
  "This function evaluates the actualStream operator for a component reference,
   given the connection sets."
  input ComponentRef streamCref;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression exp;
  output ComponentRef flowCref;
protected
  ComponentRef stream_cref;
  Integer flow_dir;
  Expression flow_exp, stream_exp, instream_exp;
  Operator op;
algorithm
  stream_cref := ComponentRef.evaluateSubscripts(streamCref);
  flowCref := associatedFlowCref(stream_cref);
  flow_dir := evaluateFlowDirection(flowCref, variables);

  // Select a branch if we know the flow direction, otherwise generate the whole
  // if-equation.
  if flow_dir == 1 then
    exp := evaluateInStream(stream_cref, sets, setsArray, variables, ctable, replacements);
  elseif flow_dir == -1 then
    exp := Expression.fromCref(stream_cref);
  else
    // actualStream(stream_var) = if flow_var > 0 then inStream(stream_var) else stream_var);
    flow_exp := Expression.fromCref(flowCref);
    stream_exp := Expression.fromCref(stream_cref);
    instream_exp := evaluateInStream(stream_cref, sets, setsArray, variables, ctable, replacements);
    op := Operator.makeGreater(ComponentRef.nodeType(flowCref));

    exp := Expression.IF(
      Type.REAL(),
      Expression.RELATION(flow_exp, op, Expression.REAL(0.0), -1),
      instream_exp, stream_exp);
  end if;

  if isSome(replacements) then
    exp := StreamFlowAlias.applyReplacementsInExp(Util.getOption(replacements), exp);
  end if;
end evaluateActualStream;

function evaluateActualStreamMul
  "Handles expressions on the form flowCref * actualStream(streamCref) where
   flowCref is associated with streamCref."
  input Expression exp;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression outExp;
protected
  Expression arg;
  array<Expression> arr;

  import NFOperator.Op;
algorithm
  outExp := match exp
    // flow * actualStream
    case Expression.BINARY(exp1 = Expression.CREF(), operator = Operator.OPERATOR(op = Op.MUL))
      guard Expression.isCallNamed(exp.exp2, "actualStream")
      algorithm
        arg := listHead(Call.arguments(Expression.callOf(exp.exp2)));
      then
        evaluateActualStreamMul2(exp.exp1, arg, exp.operator, sets, setsArray, variables, ctable, replacements);

    // actualStream * flow
    case Expression.BINARY(exp2 = Expression.CREF(), operator = Operator.OPERATOR(op = Op.MUL))
      guard Expression.isCallNamed(exp.exp1, "actualStream")
      algorithm
        arg := listHead(Call.arguments(Expression.callOf(exp.exp1)));
      then
        evaluateActualStreamMul2(exp.exp2, arg, exp.operator, sets, setsArray, variables, ctable, replacements);

    // {flow * actualStream, ...}
    case Expression.ARRAY()
      guard not arrayEmpty(exp.elements)
      algorithm
        arr := Array.map(exp.elements,
          function evaluateActualStreamMul(sets = sets, setsArray = setsArray, variables = variables,
                                           ctable = ctable, replacements = replacements));
      then
        Expression.makeExpArray(arr, Expression.typeOf(arr[1]));

    // For anything else, keep recursing and evaluating connection operators.
    else evaluateOperatorsShallow(exp, sets, setsArray, variables, ctable, replacements);
  end match;
end evaluateActualStreamMul;

function evaluateActualStreamMul2
  input Expression crefExp;
  input Expression actualStreamArg;
  input Operator op;
  input ConnectionSets.Sets sets;
  input array<list<Connector>> setsArray;
  input UnorderedMap<ComponentRef, Variable> variables;
  input CardinalityTable.Table ctable;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Expression outExp;
protected
  Expression e1, e2;
  ComponentRef cr, flow_cr;
algorithm
  e1 as Expression.CREF(cref = cr) := evaluateOperators(crefExp, sets, setsArray, variables, ctable, replacements);
  (e2, flow_cr) := evaluateActualStream(Expression.toCref(actualStreamArg), sets, setsArray, variables, ctable, replacements);
  outExp := Expression.BINARY(e1, op, e2);

  // Wrap the expression in smooth if the result would be flow_cr * (if flow_cr > 0 then ...)
  outExp := match e2
    case Expression.IF() guard ComponentRef.isEqual(cr, flow_cr) then makeSmoothCall(outExp, 0);
    else outExp;
  end match;
end evaluateActualStreamMul2;

function evaluateFlowDirection
  input ComponentRef flowCref;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Integer direction = 0;
protected
  Option<Expression> omin, omax;
  Real min_val, max_val;
algorithm
  omin := lookupVarAttr(flowCref, "min", variables);
  omin := Util.applyOption(omin, function SimplifyExp.simplify(includeScope = false));
  omax := lookupVarAttr(flowCref, "max", variables);
  omax := Util.applyOption(omax, function SimplifyExp.simplify(includeScope = false));

  direction := match (omin, omax)
    // No attributes, flow direction can't be decided.
    case (NONE(), NONE()) then 0;
    // Flow is positive if min is positive.
    case (SOME(Expression.REAL(min_val)), NONE())
      then if min_val >= 0 then 1 else 0;
    // Flow is negative if max is negative.
    case (NONE(), SOME(Expression.REAL(max_val)))
      then if max_val <= 0 then -1 else 0;
    // Flow is positive if both min and max are positive, negative if they are
    // both negative, otherwise undecideable.
    case (SOME(Expression.REAL(min_val)), SOME(Expression.REAL(max_val)))
      then
        if min_val >= 0 and max_val >= min_val then 1
        elseif max_val <= 0 and min_val <= max_val then -1
        else 0;
    // Flow is undecideable if either attribute is not a constant Real value.
    else 0;
  end match;
end evaluateFlowDirection;

function makeSmoothCall
  "Creates a smooth(order, arg) call."
  input Expression arg;
  input Integer order;
  output Expression callExp;
algorithm
  callExp := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.SMOOTH,
    {Expression.INTEGER(order), arg}, Expression.variability(arg), Purity.PURE,
    Expression.typeOf(arg)));
end makeSmoothCall;

protected function removeStreamSetElement
  "This function removes the given cref from a connection set."
  input ComponentRef cref;
  input output list<Connector> elements;
algorithm
  elements := List.deleteMemberOnTrue(cref, elements, compareCrefStreamSet);
end removeStreamSetElement;

protected function compareCrefStreamSet
  "Helper function to removeStreamSetElement. Checks if the cref in a stream set
  element matches the given cref."
  input ComponentRef cref;
  input Connector element;
  output Boolean matches;
algorithm
  matches := ComponentRef.isEqual(cref, element.name);
end compareCrefStreamSet;

function associatedFlowCref
  "Returns the flow cref that's declared in the same connector as the given
   stream cref."
  input ComponentRef streamCref;
  output ComponentRef flowCref;
protected
  Type ty;
  ComponentRef rest_cr;
  NFInstNode.ScopeRef flow_node;
algorithm
  ComponentRef.CREF(ty = ty, restCref = rest_cr) := streamCref;

  flowCref := match Type.arrayElementType(ty)
    // A connector with a single flow, append the flow node to the cref and return it.
    case Type.COMPLEX(complexTy = ComplexType.CONNECTOR(flows = {flow_node}))
      then ComponentRef.prefixCref(InstNode.borrow(flow_node),
        InstNode.getType(InstNode.borrow(flow_node)), {}, streamCref);

    // Otherwise, remove the first part of the cref and try again.
    else associatedFlowCref(rest_cr);
  end match;
end associatedFlowCref;

function lookupVar
  input ComponentRef varName;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Variable var;
protected
  Option<Variable> ovar;
algorithm
  ovar := UnorderedMap.get(varName, variables);

  if isNone(ovar) then
    ovar := UnorderedMap.get(ComponentRef.stripSubscriptsAll(varName), variables);
  end if;

  if isNone(ovar) then
    Error.addInternalError(getInstanceName() + " could not find the variable " +
      ComponentRef.toString(varName) + "\n", sourceInfo());
  end if;

  SOME(var) := ovar;
end lookupVar;

function lookupVarAttr
  input ComponentRef varName;
  input String attrName;
  input UnorderedMap<ComponentRef, Variable> variables;
  output Option<Expression> attrValue;
protected
  Variable var;
  Binding binding;
  Expression exp;
  list<Subscript> subs;
algorithm
  var := lookupVar(varName, variables);
  binding := Variable.lookupTypeAttribute(attrName, var);
  attrValue := Binding.typedExp(binding);

  // an element of an array variable (e.g. of merged components) gets the element of an array attribute
  if isSome(attrValue) and not ComponentRef.isEqual(varName, var.name) then
    SOME(exp) := attrValue;
    subs := ComponentRef.subscriptsAllFlat(varName);
    if not listEmpty(subs) and listLength(subs) <= Type.dimensionCount(Expression.typeOf(exp)) then
      attrValue := SOME(SimplifyExp.simplify(Expression.applySubscripts(subs, exp)));
    end if;
  end if;
end lookupVarAttr;

function lookupAttrInVar
  input String attrName;
  input Variable var;
  output Option<Expression> attrValue;
protected
  Binding binding;
algorithm
  binding := Variable.lookupTypeAttribute(attrName, var);
  attrValue := Binding.typedExp(binding);
end lookupAttrInVar;

function lookupFlowVarInConnector
  "Looks up the associated flow variable for a stream connector, and whether is
   was replaced with a negative alias or not (flow = -alias)."
  input Connector conn;
  input UnorderedMap<ComponentRef, Variable> variables;
  input Option<StreamFlowAlias.Replacements> replacements;
  output Variable var;
  output Boolean negated;
protected
  Expression flow_exp;
  ComponentRef flow_name;
algorithm
  flow_exp := flowExp(conn);

  // Replace the flow variable with its alias if it has one.
  if isSome(replacements) then
    flow_exp := StreamFlowAlias.applyReplacementsInExp(Util.getOption(replacements), flow_exp);
  end if;

  // flow_exp is either flow_name or -flow_name.
  (flow_name, negated) := expFlowName(flow_exp);
  var := lookupVar(flow_name, variables);
end lookupFlowVarInConnector;

function expFlowName
  input Expression exp;
  output ComponentRef name;
  output Boolean negated;
algorithm
  (name, negated) := match exp
    case Expression.CREF() then (exp.cref, false);
    case Expression.UNARY()
      algorithm
        (name, negated) := expFlowName(exp.exp);
      then
        (name, not negated);
  end match;
end expFlowName;

annotation(__OpenModelica_Interface="nf_frontend");
end NFConnectEquations;

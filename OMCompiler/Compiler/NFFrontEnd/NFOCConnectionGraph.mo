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

encapsulated package NFOCConnectionGraph
" file:        NFOCConnectionGraph.mo
  package:     NFOCConnectionGraph
  description: Constant propagation of expressions


  This module contains a connection breaking algorithm and
  related data structures. The input of the algorithm is
  collected to NFOCConnectionGraph record during instantiation.
  The entry point to the algorithm is findResultGraph.

  The algorithm is implemented using a disjoint-set
  data structure that represents the components of
  elements so far connected.
  Each component has an unique canonical element.
  The data structure is implemented by a hash table, that
  contains an entry for each non-canonical element so that
  a path beginning from some element eventually ends to the
  canonical element of the same component.

  Roots are represented as connections to dummy root
  element. In this way, all elements will be in the
  same component after the algorithm finishes assuming
  that the model is valid.

  TODO! FIXME! adrpo 2014-10-05
  - non standard operators: Connections.uniqueRoot and Connections.uniqueRootIndices are only partially implemented
  - Connections.uniqueRoot currently does nothing, only collects information
  - Connections.uniqueRootIndices needs to be implemented, it returns an array of ones (1) of size of first input
  - See specification for these here (Modelica_StateGraph2):
    https://github.com/modelica/Modelica_StateGraph2 and
    https://trac.modelica.org/Modelica/ticket/984 and
    http://www.ep.liu.se/ecp/043/041/ecp09430108.pdf
  - any takers for the actual implementation? :)

"

public
import FlatModel = NFFlatModel;
import ComponentRef = NFComponentRef;
import Equation = NFEquation;
import NFConnections;
import Variable = NFVariable;

type FlatEdge = NFConnections.BrokenEdge
"a tuple with two crefs and equation(s) for calling the equalityConstraint function call";
type FlatEdges = NFConnections.BrokenEdges
"a lit of broken edges";


protected
import Absyn;
import DAE;
import NFBuiltin;
import Binding = NFBinding;
import Call = NFCall;
import Ceval = NFCeval;
import Class = NFClass;
import Component = NFComponent;
import Dimension = NFDimension;
import DisjointSets;
import NFFunction.Function;
import NFInstNode.InstNode;
  import NFInstNode;
import Operator = NFOperator;
import NFOperator.Op;
import Expression = NFExpression;
import Type = NFType;
import MetaModelica.Dangerous.listReverseInPlace;
import Connector = NFConnector;
import ElementSource;
import Typing = NFTyping;
import NFPrefixes.Variability;
import Error;
import Connections = NFConnections;
import Connection = NFConnection;
import InstContext = NFInstContext;
import UnorderedMap;
import UnorderedSet;

type Edge  = tuple<ComponentRef,ComponentRef> "an edge is a tuple with two component references";
type Edges = list<Edge> "A list of edges";

type DefiniteRoot  = ComponentRef "root defined with Connection.root";
type DefiniteRoots = list<ComponentRef> "roots defined with Connection.root";
type UniqueRoots = list<tuple<ComponentRef,Expression>> "roots defined with Connection.uniqueRoot";

type PotentialRoot = tuple<ComponentRef,Real> "potential root defined with Connections.potentialRoot";
type PotentialRoots = list<tuple<ComponentRef,Real>> "potential roots defined with Connections.potentialRoot";

uniontype NFOCConnectionGraph "Input structure for connection breaking algorithm. It is collected during instantiation phase."
  record GRAPH
    Boolean updateGraph;
    DefiniteRoots definiteRoots "Roots defined with Connection.root";
    PotentialRoots potentialRoots "Roots defined with Connection.potentialRoot";
    UniqueRoots uniqueRoots "Roots defined with Connection.uniqueRoot";
    Edges branches "Edges defined with Connection.branch";
    FlatEdges connections "Edges defined with connect statement";
  end GRAPH;
end NFOCConnectionGraph;

constant NFOCConnectionGraph EMPTY = GRAPH( true, {}, {}, {}, {}, {} ) "Initial connection graph with no edges in it.";

type ConnectionsOperator = enumeration(
  BRANCH,
  ROOT,
  POTENTIAL_ROOT,
  IS_ROOT,
  ROOTED,
  UNIQUE_ROOT,
  UNIQUE_ROOT_INDICES,
  NOT_OPERATOR
);

type CrefCrefTable = UnorderedMap<ComponentRef, ComponentRef>;
type CrefIndexTable = UnorderedMap<ComponentRef, Integer>;
type CrefRootsTable = UnorderedMap<ComponentRef, DefiniteRoots>;

package CrefSets
  extends DisjointSets(redeclare type Entry = ComponentRef);

  redeclare function extends EntryHash
  algorithm
    hash := ComponentRef.hash(entry);
  end EntryHash;

  redeclare function extends EntryEqual
  algorithm
    isEqual := ComponentRef.isEqual(entry1, entry2);
  end EntryEqual;

  redeclare function extends EntryString
  algorithm
    str := ComponentRef.toString(entry);
  end EntryString;
end CrefSets;

public
partial function IsDeletedFn
  input ComponentRef cref;
  output Boolean res;
end IsDeletedFn;

function handleOverconstrainedConnections
"@author: adrpo
 goes over all equations from the FlatModel and:
 1. builds the overconstrained connection graph from:
   - connect, Connections.branch
   - Connections.root, Connections.potentialRoot
 2. Breaks the overconstrained connection graph
    and replaces the broken connects with a call
    to the equalityConstraint function
 3. using the graph evaluates:
   - Connections.isRoot, Connections.rooted, rooted
 4. partially handles non-standard
   - Connections.uniqueRoot
   - Connections.uniqueRootIndices"
  input output FlatModel flatModel;
  input Connections conns;
  input IsDeletedFn isDeleted;
  output FlatEdges broken;
protected
  NFOCConnectionGraph graph = EMPTY;
  FlatEdges connected;
  list<Equation> eql;
  Boolean print_trace = Flags.isSet(Flags.CGRAPH);
algorithm
  // Add roots and branches from the model to the graph.
  graph := addBreakableBranches(conns.connections, isDeleted, print_trace, graph);
  (eql, graph) := addRootsAndBranches(List.flatten(list(expandArrayOperatorCall(eq) for eq in flatModel.equations)), print_trace, graph);
  flatModel.equations := eql;
  if Flags.getConfigBool(Flags.CHECK_MODEL) then
    flatModel.outsideEquations := countOutsideEquations(graph, flatModel.variables);
  end if;

  // now we have the graph, remove the broken connects and evaluate the equation operators
  (flatModel, connected, broken) := handleOverconstrainedConnections_dispatch(graph, flatModel);
  flatModel.equations := removeBrokenConnects(flatModel.equations, connected, broken, isDeleted);
end handleOverconstrainedConnections;

function handleOverconstrainedArrayConnections
  "handleOverconstrainedConnections for the array connection handler, where the
   connect equations and the equations of arrays of components stay for loops:
   the graph is built from a copy of the equations with the for loops unrolled
   (unrolledEquations, conns collected from them), the Connections.* operators
   are evaluated inside the for loops of the model and Connections.root, branch
   and potentialRoot are removed from them. The connect equations stay for the
   array handler, broken connections are returned and not removed."
  input output FlatModel flatModel;
  input list<Equation> unrolledEquations;
  input Connections conns;
  input IsDeletedFn isDeleted;
  output FlatEdges broken;
protected
  NFOCConnectionGraph graph = EMPTY;
  FlatEdges connected;
  list<ComponentRef> roots;
  CrefIndexTable rooted;
  Boolean print_trace = Flags.isSet(Flags.CGRAPH);
algorithm
  graph := addBreakableBranches(conns.connections, isDeleted, print_trace, graph);
  (_, graph) := addRootsAndBranches(List.flatten(list(expandArrayOperatorCall(eq) for eq in unrolledEquations)), print_trace, graph);
  flatModel.equations := removeConnectionsOperatorCalls(flatModel.equations);
  if Flags.getConfigBool(Flags.CHECK_MODEL) then
    flatModel.outsideEquations := countOutsideEquations(graph, flatModel.variables);
  end if;

  (roots, connected, broken) := findResultGraph(graph, FlatModel.fullName(flatModel));
  if print_trace then
    print("Array connections, roots: " + stringDelimitList(List.map(roots, ComponentRef.toString), ", ") + "\n");
    print("Branches: " + intString(listLength(getBranches(graph))) + ", connections: " + intString(listLength(getConnections(graph)))
      + ", potential roots: " + intString(listLength(getPotentialRoots(graph))) + "\n");
  end if;
  rooted := buildRootedTable(roots, connected, graph);
  flatModel.variables := list(evalConnectionsOperatorsVar(roots, rooted, graph, v) for v in flatModel.variables);
  flatModel.equations := list(Equation.mapExp(eq,
      function evaluateOperators(rooted = rooted, roots = roots, graph = graph, info = Equation.info(eq)))
    for eq in flatModel.equations);
  flatModel.initialEquations := list(Equation.mapExp(eq,
      function evaluateOperators(rooted = rooted, roots = roots, graph = graph, info = Equation.info(eq)))
    for eq in flatModel.initialEquations);
end handleOverconstrainedArrayConnections;

protected
function countOutsideEquations
  "Each spanning tree without a root that contains a public overdetermined
   connector gets a root from the outside. This adds the difference between the
   size of the type and the size of the residue, MLS 3.7 section 4.8."
  input NFOCConnectionGraph graph;
  input list<Variable> variables;
  output Integer size = 0;
protected
  CrefCrefTable table;
  UnorderedSet<ComponentRef> nodes = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  UnorderedSet<ComponentRef> trees = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  ComponentRef tree;
  Component comp;
  Integer residue;
algorithm
  for v in variables loop
    if Variable.isPublic(v) and isOverconstrainedCref(v.name) and
       Component.isConnector(InstNode.component(ComponentRef.node(ComponentRef.last(v.name)))) then
      for c in componentElements(getOverconstrainedCref(v.name)) loop
        UnorderedSet.add(c, nodes);
      end for;
    end if;
  end for;

  if UnorderedSet.isEmpty(nodes) then
    return;
  end if;

  table := resultGraphWithRoots(graph.definiteRoots);
  addBranchesToTable(table, graph.branches);
  addConnections(table, graph.connections);
  addPotentialRootsToTable(table, graph.potentialRoots, graph.definiteRoots, NFBuiltin.TIME_CREF);
  UnorderedSet.add(canonical(table, NFBuiltin.TIME_CREF), trees);

  for n in UnorderedSet.toList(nodes) loop
    tree := canonical(table, n);

    if not UnorderedSet.contains(tree, trees) then
      UnorderedSet.add(tree, trees);
      comp := InstNode.component(ComponentRef.node(n));
      residue := Component.countConnectorVars(comp);
      size := size + Type.sizeOf(Component.getType(comp)) - residue;
    end if;
  end for;
end countOutsideEquations;

function expandArrayOperatorCall
  "Connections.root, potentialRoot, uniqueRoot and branch of an array of
   components (e.g. Connections.branch(line.a.theta, line.b.theta) for line[N])
   as one call for each component, like for scalarized equations."
  input Equation eq;
  output list<Equation> eqs;
protected
  Call call;
  list<Expression> args, rest;
  list<list<ComponentRef>> elems;
  ComponentRef cref;
  Integer n;
algorithm
  eqs := match eq
    case Equation.NORETCALL(exp = Expression.CALL(call = call as Call.TYPED_CALL(arguments = args)))
      guard isGraphOperator(eq) and List.any(args, isComponentArrayCref)
      algorithm
        // the crefs arguments element by element, the other ones (priority) as they are
        elems := list(match a case Expression.CREF() then componentElements(a.cref); else {}; end match for a in args);
        n := max(listLength(e) for e in elems);
        eqs := {};
        for i in n:-1:1 loop
          call.arguments := list(match a
            case Expression.CREF() algorithm
              cref := listGet(e, i);
            then Expression.CREF(ComponentRef.getSubscriptedType(cref), cref);
            else a; end match threaded for a in args, e in elems);
          eqs := Equation.NORETCALL(Expression.CALL(call), eq.scope, eq.source) :: eqs;
        end for;
      then eqs;
    else {eq};
  end match;
end expandArrayOperatorCall;

function isComponentArrayCref
  "true for a cref of an array of components, e.g. line.a.theta for line[N],
   also if the array has a single element"
  input Expression exp;
  output Boolean b;
protected
  list<ComponentRef> elems;
algorithm
  b := match exp
    case Expression.CREF()
      algorithm
        elems := componentElements(exp.cref);
      then listLength(elems) <> 1 or not ComponentRef.isEqual(listHead(elems), ComponentRef.stripSubscripts(exp.cref));
    else false;
  end match;
end isComponentArrayCref;

function componentElements
  "The elements of the arrays of components a cref refers to, without the
   dimensions of the variable itself (theta[2] stays one variable)."
  input ComponentRef cref;
  output list<ComponentRef> elems;
algorithm
  elems := list(ComponentRef.stripSubscripts(c) for c in listReverse(ComponentRef.scalarizeAll(cref, false)));
  elems := uniqueInOrder(elems);
end componentElements;

function uniqueInOrder
  "the crefs without duplicates, in their order (the elements of the arguments
   of an operator call are paired by position)"
  input list<ComponentRef> crefs;
  output list<ComponentRef> unique = {};
protected
  UnorderedSet<ComponentRef> seen = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
algorithm
  for cr in crefs loop
    if not UnorderedSet.contains(cr, seen) then
      UnorderedSet.add(cr, seen);
      unique := cr :: unique;
    end if;
  end for;
  unique := listReverse(unique);
end uniqueInOrder;

function removeConnectionsOperatorCalls
  "Removes Connections.root, branch, potentialRoot and uniqueRoot calls, also
   inside for loops; a for loop that has nothing else is removed."
  input list<Equation> equations;
  output list<Equation> outEquations = {};
algorithm
  for eq in equations loop
    outEquations := match eq
      case Equation.NORETCALL(exp = Expression.CALL(call = Call.TYPED_CALL()))
        guard isGraphOperator(eq)
        then outEquations;
      case Equation.FOR() algorithm
        eq.body := removeConnectionsOperatorCalls(eq.body);
      then if listEmpty(eq.body) then outEquations else eq :: outEquations;
      else eq :: outEquations;
    end match;
  end for;
  outEquations := listReverseInPlace(outEquations);
end removeConnectionsOperatorCalls;

function isGraphOperator
  input Equation eq;
  output Boolean b;
protected
  Function fn;
algorithm
  Equation.NORETCALL(exp = Expression.CALL(call = Call.TYPED_CALL(fn = fn))) := eq;
  b := match identifyConnectionsOperator(Function.name(fn))
    case ConnectionsOperator.ROOT then true;
    case ConnectionsOperator.POTENTIAL_ROOT then true;
    case ConnectionsOperator.UNIQUE_ROOT then true;
    case ConnectionsOperator.BRANCH then true;
    else false;
  end match;
end isGraphOperator;


function addBreakableBranches
  "Adds breakable branches, i.e. normal connections, to the graph."
  input list<Connection> connections;
  input IsDeletedFn isDeleted;
  input Boolean printTrace;
  input output NFOCConnectionGraph graph;
protected
  CrefSets.Sets breakable;
  Connector c1, c2;
  list<ComponentRef> lhs_crefs, rhs_crefs;
  ComponentRef rhs;
  Integer lhs_set, rhs_set;
algorithm
  // Disjoint sets used to check for redundant breakable branches.
  breakable := CrefSets.emptySets(3);

  // Add breakable branches to the graph.
  for conn in connections loop
    Connection.CONNECTION(lhs = c1, rhs = c2) := conn;

    lhs_crefs := getOverconstrainedCrefs(c1, isDeleted);
    rhs_crefs := getOverconstrainedCrefs(c2, isDeleted);

    for lhs in lhs_crefs loop
      rhs :: rhs_crefs := rhs_crefs;
      (lhs_set, breakable) := CrefSets.findSet(lhs, breakable);
      (rhs_set, breakable) := CrefSets.findSet(rhs, breakable);

      // Add the breakable branch to the graph if the connectors are not already
      // in the same set, otherwise the branch is redundant and should be ignored.
      if lhs_set <> rhs_set then
        graph := addConnection(lhs, rhs, c1.source, printTrace, graph);
        // Merge the sets of the two connectors.
        breakable := CrefSets.union(lhs_set, rhs_set, breakable);
      end if;
    end for;
  end for;
end addBreakableBranches;

function addRootsAndBranches
  "Adds roots and nonbreakable branches in a list of equations to the graph."
  input list<Equation> equations;
  input Boolean printTrace;
        output list<Equation> outEquations = {};
  input output NFOCConnectionGraph graph;
protected
  Call call;
  list<Expression> args;
  Expression arg1, arg2, root, msg;
  ComponentRef cref, lhs, rhs;
  Integer priority;
algorithm
  for eq in equations loop
    outEquations := match eq
      case Equation.NORETCALL(exp = Expression.CALL(call as Call.TYPED_CALL(arguments = args)))
        then match identifyConnectionsOperator(Function.name(call.fn))
          case ConnectionsOperator.ROOT
            algorithm
              {Expression.CREF(cref = cref)} := args;
              graph := addDefiniteRoot(cref, printTrace, graph);
            then outEquations;

          case ConnectionsOperator.POTENTIAL_ROOT
            algorithm
              {arg1, arg2} := args;
              Expression.CREF(cref = cref) := arg1;
              Expression.INTEGER(value = priority) := Ceval.evalExp(arg2);
              graph := addPotentialRoot(cref, priority, printTrace, graph);
            then
              outEquations;

          case ConnectionsOperator.UNIQUE_ROOT
            algorithm
              graph := match args
                case {root as Expression.CREF(cref = cref)}
                  then addUniqueRoots(root, Expression.STRING(""), printTrace, graph);
                case {root as Expression.CREF(cref = cref), msg}
                  then addUniqueRoots(root, msg, printTrace, graph);
              end match;
            then outEquations;

          case ConnectionsOperator.BRANCH
            algorithm
              {Expression.CREF(cref = lhs), Expression.CREF(cref = rhs)} := args;
              graph := addBranch(lhs, rhs, printTrace, graph);
            then outEquations;

          else eq :: outEquations;
        end match;

      else eq::outEquations;
    end match;
  end for;

  outEquations := listReverseInPlace(outEquations);
end addRootsAndBranches;

function generateEqualityConstraintEquation
  input ComponentRef lhs;
  input ComponentRef rhs;
  input DAE.ElementSource source;
  output Equation equalityConstraintEq;
protected
  InstContext.Type context;
  ComponentRef fcref_rhs, fcref_lhs;
  Expression exp_rhs, exp_lhs;
  Type ty;
  SourceInfo info = ElementSource.getInfo(source);
algorithm
  context := intBitOr(NFInstContext.EQUATION, NFInstContext.CONNECT);

  fcref_rhs := Function.lookupFunctionSimple("equalityConstraint", InstNode.classScope(ComponentRef.node(lhs)), context);
  fcref_rhs := Function.instFunctionRef(fcref_rhs, context, Absyn.dummyInfo);
  exp_rhs := Expression.CALL(Call.UNTYPED_CALL(fcref_rhs, {Expression.fromCref(lhs), Expression.fromCref(rhs)}, {}));
  (exp_rhs, ty) := Typing.typeExp(exp_rhs, context, info);

  fcref_lhs := Function.lookupFunctionSimple("fill", InstNode.topScope(ComponentRef.node(lhs)), context);
  fcref_lhs := Function.instFunctionRef(fcref_lhs, context, Absyn.dummyInfo);
  exp_lhs := Expression.CALL(Call.UNTYPED_CALL(fcref_lhs, Expression.REAL(0.0)::list(Dimension.sizeExp(d) for d in Type.arrayDims(ty)), {}));
  (exp_lhs, ty) := Typing.typeExp(exp_lhs, context, info);

  equalityConstraintEq := Equation.makeEquality(exp_rhs, exp_lhs, ty, source);
end generateEqualityConstraintEquation;

function getOverconstrainedCrefs
  input Connector conn;
  input IsDeletedFn isDeleted;
  output list<ComponentRef> crefs;
protected
  list<Connector> conns;
algorithm
  conns := Connector.split(conn);
  conns := listReverse(List.mapFlatReverse(conns, Connector.scalarizePrefix));
  crefs := list(getOverconstrainedCref(c.name) for c
    guard not isDeleted(c.name) and isOverconstrainedCref(c.name) in conns);
  crefs := List.uniqueOnTrue(crefs, ComponentRef.isEqual);
end getOverconstrainedCrefs;

function isOverconstrainedCref
  input ComponentRef cref;
  output Boolean b = false;
protected
  InstNode node;
  ComponentRef rest;
algorithm
    b := match cref
      case ComponentRef.CREF(origin = NFComponentRef.Origin.CREF, restCref = rest)
        then Class.isOverdetermined(InstNode.getClass(ComponentRef.node(cref))) or isOverconstrainedCref(rest);
      else false;
    end match;
end isOverconstrainedCref;

function getOverconstrainedCref
  input ComponentRef cref;
  output ComponentRef c;
protected
  InstNode node;
  ComponentRef rest;
algorithm
    c := match cref
      case ComponentRef.CREF(origin = NFComponentRef.Origin.CREF, restCref = rest)
        then
          if Class.isOverdetermined(InstNode.getClass(ComponentRef.node(cref))) then cref else getOverconstrainedCref(rest);
    end match;
end getOverconstrainedCref;

function handleOverconstrainedConnections_dispatch
"author: adrpo
 this function gets the connection graph and the existing DAE and:
 - returns a list of broken connects and one list of connected connects
 - evaluates Connections.isRoot in the input DAE
 - evaluates Connections.uniqueRootIndices in the input DAE
 - evaluates the rooted operator in the input DAE"
  input NFOCConnectionGraph graph;
  input output FlatModel flatModel;
        output FlatEdges connected;
        output FlatEdges broken;
protected
  list<ComponentRef> roots;
  CrefIndexTable rooted;
algorithm
  try
    if Flags.isSet(Flags.CGRAPH) then
      print("Summary:\n\t" +
       "Nr Roots:           " + intString(listLength(getDefiniteRoots(graph))) + "\n\t" +
       "Nr Potential Roots: " + intString(listLength(getPotentialRoots(graph))) + "\n\t" +
       "Nr Unique Roots:    " + intString(listLength(getUniqueRoots(graph))) + "\n\t" +
       "Nr Branches:        " + intString(listLength(getBranches(graph))) + "\n\t" +
       "Nr Connections:     " + intString(listLength(getConnections(graph))) + "\n");
    end if;

    (roots, connected, broken) := findResultGraph(graph, FlatModel.fullName(flatModel));

    if Flags.isSet(Flags.CGRAPH) then
      print("Roots: " + stringDelimitList(List.map(roots, ComponentRef.toString), ", ") + "\n");
      print("Broken connections: " + stringDelimitList(List.map1(broken, printConnectionStr, "broken"), ", ") + "\n");
      print("Allowed connections: " + stringDelimitList(List.map1(connected, printConnectionStr, "allowed"), ", ") + "\n");
    end if;

    rooted := buildRootedTable(roots, connected, graph);
    flatModel.variables := list(evalConnectionsOperatorsVar(roots, rooted, graph, v) for v in flatModel.variables);
    flatModel.equations := evalConnectionsOperatorsEqs(roots, rooted, graph, flatModel.equations);
    flatModel.initialEquations := evalConnectionsOperatorsEqs(roots, rooted, graph, flatModel.initialEquations);
  else
    true := Flags.isSet(Flags.CGRAPH);
    print("- NFOCConnectionGraph.handleOverconstrainedConnections failed for model: " + FlatModel.fullName(flatModel) + "\n");
    fail();
  end try;
end handleOverconstrainedConnections_dispatch;

function addDefiniteRoot
  "Adds a new definite root to NFOCConnectionGraph"
  input ComponentRef root;
  input Boolean printTrace;
  input output NFOCConnectionGraph graph;
algorithm
  if printTrace then
    print("- NFOCConnectionGraph.addDefiniteRoot(" + ComponentRef.toString(root) + ")\n");
  end if;

  graph.definiteRoots := root :: graph.definiteRoots;
end addDefiniteRoot;

function addPotentialRoot
  "Adds a new potential root to NFOCConnectionGraph"
  input ComponentRef root;
  input Real priority;
  input Boolean printTrace;
  input output NFOCConnectionGraph graph;
algorithm
  if printTrace then
    print("- NFOCConnectionGraph.addPotentialRoot(" + ComponentRef.toString(root) +
          ", " + realString(priority) + ")" + "\n");
  end if;

  graph.potentialRoots := (root, priority) :: graph.potentialRoots;
end addPotentialRoot;

function addUniqueRoots
  "Adds a new unique root to NFOCConnectionGraph"
  input Expression roots;
  input Expression message;
  input Boolean printTrace;
  input output NFOCConnectionGraph graph;
protected
  UniqueRoots unique_roots = graph.uniqueRoots;
algorithm
  for root in Expression.arrayScalarElements(roots) loop
    unique_roots := match root
      case Expression.CREF()
        algorithm
          if printTrace then
            print("- NFOCConnectionGraph.addUniqueRoots(" + Expression.toString(root) +
                  ", " + Expression.toString(message) + ")\n");
          end if;
        then
          (root.cref, message) :: unique_roots;

      else
        algorithm
          // TODO! FIXME! print some meaningful error message here that the input is not an array of roots or a cref
        then
          unique_roots;

    end match;
  end for;
end addUniqueRoots;

function addBranch
  input ComponentRef ref1;
  input ComponentRef ref2;
  input Boolean printTrace;
  input output NFOCConnectionGraph graph;
algorithm
  if printTrace then
    print("- NFOCConnectionGraph.addBranch(" + ComponentRef.toString(ref1) + ", " + ComponentRef.toString(ref2) + ")\n");
  end if;

  graph.branches := (ref1, ref2) :: graph.branches;
end addBranch;

function addConnection
  "Adds a new connection to NFOCConnectionGraph"
  input ComponentRef ref1;
  input ComponentRef ref2;
  input DAE.ElementSource source;
  input Boolean printTrace;
  input output NFOCConnectionGraph graph;
algorithm
  if printTrace then
    print("- NFOCConnectionGraph.addConnection(" + ComponentRef.toString(ref1) + ", " + ComponentRef.toString(ref2) + ")\n");
  end if;

  graph.connections := FlatEdge.BROKEN_EDGE(ref1, ref2, source, {}) :: graph.connections;
end addConnection;

// ************************************* //
// ********* protected section ********* //
// ************************************* //

protected import Debug;
protected import Flags;
protected import List;
protected import Util;
protected import System;
protected import IOStream;
protected import Settings;

protected function canonical
"Returns the canonical element of the component where input element belongs to.
 See explanation at the top of file."
  input CrefCrefTable inPartition;
  input ComponentRef inRef;
  output ComponentRef outCanonical;
protected
  Option<ComponentRef> cref_opt;

algorithm
  cref_opt := UnorderedMap.get(inRef, inPartition);

  outCanonical := match cref_opt
    case SOME(outCanonical) then canonical(inPartition, outCanonical);
    else inRef;
  end match;
end canonical;

protected function areInSameComponent
"Tells whether the elements belong to the same component.
 See explanation at the top of file."
  input CrefCrefTable partition;
  input ComponentRef ref1;
  input ComponentRef ref2;
  output Boolean outResult;
algorithm
  outResult := ComponentRef.isEqual(canonical(partition, ref1),
                                    canonical(partition, ref2));
end areInSameComponent;


protected function connectBranchComponents
"Tries to connect two components whose elements are given. Depending
 on wheter the connection success or not (i.e are the components already
 connected), adds either inConnectionDae or inBreakDae to the list of
 DAE elements."
  input CrefCrefTable partition;
  input ComponentRef ref1;
  input ComponentRef ref2;
algorithm
  connectCanonicalComponents(partition,
    canonical(partition, ref1), canonical(partition, ref2));
end connectBranchComponents;

protected function connectComponents
"Tries to connect two components whose elements are given. Depending
 on wheter the connection success or not (i.e are the components already
 connected), adds either inConnectionDae or inBreakDae to the list of
 DAE elements."
  input CrefCrefTable partition;
  input FlatEdge edge;
  output FlatEdges outConnectedConnections;
  output FlatEdges outBrokenConnections;
protected
  ComponentRef canon1, canon2;
  Equation eq;
algorithm
  try
    canon1 := canonical(partition, edge.lhs);
    canon2 := canonical(partition, edge.rhs);
    false := connectCanonicalComponents(partition, canon1, canon2);

    // debug print
    if Flags.isSet(Flags.CGRAPH) then
      Debug.trace("- NFOCConnectionGraph.connectComponents: should remove equations generated from: connect(" +
         ComponentRef.toString(edge.lhs) + ", " +
         ComponentRef.toString(edge.rhs) + ") and add {0, ..., 0} = equalityConstraint(cr1, cr2) instead.\n");
    end if;

    // break the connect(ref1, ref2)
    outConnectedConnections := {};
    eq := generateEqualityConstraintEquation(edge.lhs, edge.rhs, edge.source);
    outBrokenConnections := {FlatEdge.BROKEN_EDGE(edge.lhs, edge.rhs, edge.source, {eq})};
  else
    // leave the connect(ref1,ref2)
    outConnectedConnections := {edge};
    outBrokenConnections := {};
  end try;
end connectComponents;

protected function connectCanonicalComponents
"Tries to connect two components whose canonical elements are given.
 Helper function for connectionComponents."
  input CrefCrefTable inPartition;
  input ComponentRef inRef1;
  input ComponentRef inRef2;
  output Boolean outReallyConnected;
algorithm
  outReallyConnected := not ComponentRef.isEqual(inRef1, inRef2);

  if outReallyConnected then
    UnorderedMap.add(inRef1, inRef2, inPartition);
  end if;
end connectCanonicalComponents;

protected function addRootsToTable
"Adds a root the the graph. This is implemented by connecting the root to inFirstRoot element."
  input CrefCrefTable table;
  input list<ComponentRef> roots;
  input ComponentRef firstRoot;
protected
  ComponentRef root;
algorithm
  for root in roots loop
    UnorderedMap.add(root, firstRoot, table);
  end for;
end addRootsToTable;

protected function resultGraphWithRoots
"Creates an initial graph with given definite roots."
  input list<ComponentRef> roots;
  output CrefCrefTable outTable;
protected
  ComponentRef dummyRoot;
algorithm
  dummyRoot := NFBuiltin.TIME_CREF;
  outTable := newCrefCrefTable();
  addRootsToTable(outTable, roots, dummyRoot);
end resultGraphWithRoots;

protected function addBranchesToTable
"Adds all branches to the graph."
  input CrefCrefTable table;
  input Edges branches;
protected
  ComponentRef ref1, ref2;
algorithm
  for branch in branches loop
    (ref1, ref2) := branch;
    connectBranchComponents(table, ref1, ref2);
  end for;
end addBranchesToTable;

protected function ord
"An ordering function for potential roots."
  input PotentialRoot inEl1;
  input PotentialRoot inEl2;
  output Boolean outBoolean;
algorithm
  outBoolean := match (inEl1, inEl2)
    local
      Real r1, r2;
      ComponentRef c1, c2;
      String s1, s2;

    case((c1,r1), (c2,r2)) // if equal order by cref
      guard realEq(r1, r2)
      then stringCompare(ComponentRef.toString(c1), ComponentRef.toString(c2)) == 1;

    case((_,r1), (_,r2))
      then r1 > r2;
  end match;
end ord;

protected function addPotentialRootsToTable
"Adds all potential roots to graph."
  input CrefCrefTable table;
  input PotentialRoots potentialRoots;
  input DefiniteRoots roots;
  input ComponentRef firstRoot;
  output DefiniteRoots outRoots = roots;
protected
  ComponentRef potential_root, canon1, canon2;
algorithm
  canon2 := canonical(table, firstRoot);

  for p in potentialRoots loop
    (potential_root, _) := p;
    canon1 := canonical(table, potential_root);

    if connectCanonicalComponents(table, canon1, canon2) then
      outRoots := potential_root :: outRoots;
    end if;
  end for;
end addPotentialRootsToTable;

protected function addConnections
"Adds all connections to graph."
  input CrefCrefTable table;
  input FlatEdges inConnections;
  output FlatEdges outConnectedConnections = {};
  output FlatEdges outBrokenConnections = {};
protected
  FlatEdges connected, broken;
algorithm
  for c in inConnections loop
    (connected, broken) := connectComponents(table, c);
    outConnectedConnections := listAppend(connected, outConnectedConnections);
    outBrokenConnections := listAppend(broken, outBrokenConnections);
  end for;
end addConnections;

protected function findResultGraph
"Given NFOCConnectionGraph structure, breaks all connections,
 determines roots and generates a list of dae elements."
  input  NFOCConnectionGraph inGraph;
  input  String modelNameQualified;
  output DefiniteRoots outRoots;
  output FlatEdges outConnectedConnections;
  output FlatEdges outBrokenConnections;
algorithm
  (outRoots, outConnectedConnections, outBrokenConnections) := match inGraph
    local
      DefiniteRoots definiteRoots, finalRoots;
      PotentialRoots potentialRoots, orderedPotentialRoots;
      UniqueRoots uniqueRoots;
      Edges branches;
      FlatEdges connections, broken, connected;
      CrefCrefTable table;
      ComponentRef dummyRoot;
      String brokenConnectsViaGraphViz;
      list<String> userBrokenLst;
      list<list<String>> userBrokenLstLst;
      list<tuple<String,String>> userBrokenTplLst;

    // deal with empty connection graph
    case GRAPH(definiteRoots = {}, potentialRoots = {}, uniqueRoots = {}, branches = {}, connections = {})
      then ({}, {}, {});

    // we have something in the connection graph
    case GRAPH(definiteRoots = definiteRoots, potentialRoots = potentialRoots, uniqueRoots = uniqueRoots,
                   branches = branches, connections = connections)
      algorithm
        // reverse the conenction list to have them as in the model
        connections := listReverse(connections);
        // add definite roots to the table
        table := resultGraphWithRoots(definiteRoots);
        // add branches to the table
        addBranchesToTable(table, branches);
        // order potential roots in the order or priority
        orderedPotentialRoots := List.sort(potentialRoots, ord);

        if Flags.isSet(Flags.CGRAPH) then
          print("Ordered Potential Roots: " + stringDelimitList(List.map(orderedPotentialRoots, printPotentialRootTuple), ", ") + "\n");
        end if;

        // add connections to the table and return the broken/connected connections
        (connected, broken) := addConnections(table, connections);

        // create a dummy root
        dummyRoot := NFBuiltin.TIME_CREF;
        // select final roots
        finalRoots := addPotentialRootsToTable(table, orderedPotentialRoots, definiteRoots, dummyRoot);

        // generate the graphviz representation and display
        brokenConnectsViaGraphViz := generateGraphViz(modelNameQualified, definiteRoots, potentialRoots, uniqueRoots, branches, connections, finalRoots, broken);

        if stringEq(brokenConnectsViaGraphViz, "")
        then
          // if brokenConnectsViaGraphViz is empty, the user wants to use the current breaking!
        else
          // interpret brokenConnectsViaGraphViz and pass it to the breaking algorithm again
          // graphviz returns the broken connects as: cr1|cr2#cr3|cr4#
          userBrokenLst := Util.stringSplitAtChar(brokenConnectsViaGraphViz, "#");
          userBrokenLstLst := List.map1(userBrokenLst, Util.stringSplitAtChar, "|");
          userBrokenTplLst := makeTuple(userBrokenLstLst);
          print("User selected the following connect edges for breaking:\n\t" + stringDelimitList(List.map(userBrokenTplLst, printTupleStr), "\n\t") + "\n");
          // print("\nBefore ordering:\n");
          printFlatEdges(connections);
          // order the connects with the input given by the user!
          connections := orderConnectsGuidedByUser(connections, userBrokenTplLst);
          // reverse the reverse! uh oh!
          connections := listReverse(connections);
          print("\nAfer ordering:\n");
          // printFlatEdges(connections);
          // call findResultGraph again with ordered connects!
          (finalRoots, connected, broken) :=
             findResultGraph(GRAPH(false, definiteRoots, potentialRoots, uniqueRoots, branches, connections), modelNameQualified);
        end if;

      then
        (finalRoots, connected, broken);

  end match;
end findResultGraph;

protected function orderConnectsGuidedByUser
  input FlatEdges inConnections;
  input list<tuple<String,String>> inUserSelectedBreaking;
  output FlatEdges outOrderedConnections;
protected
  FlatEdges front = {};
  FlatEdges back = {};
  String sc1,sc2;
algorithm
  for e in inConnections loop
    sc1 := ComponentRef.toString(e.lhs);
    sc2 := ComponentRef.toString(e.rhs);

    if listMember((sc1, sc2), inUserSelectedBreaking) or listMember((sc2, sc1), inUserSelectedBreaking) then
      // put them at the end to be tried last (more chance to be broken)
      back := e::back;
    else
      // put them at the front to be tried first (less chance to be broken)
      front := e::front;
    end if;
  end for;
  outOrderedConnections := List.append_reverse(front, back);
end orderConnectsGuidedByUser;

protected function printTupleStr
  input tuple<String,String> inTpl;
  output String out;
algorithm
  out := match inTpl
    local
      String c1,c2;
    case (c1,c2) then c1 + " -- " + c2;
  end match;
end printTupleStr;

protected function makeTuple
  input list<list<String>> inLstLst;
  output list<tuple<String,String>> outLst;
algorithm
  outLst := match inLstLst
    local
      String c1,c2;
      list<list<String>> rest;
      list<tuple<String,String>> lst;
      list<String> bad;

    // empty case
    case {} then {};
    // somthing case
    case {c1,c2}::rest
      algorithm
        lst := makeTuple(rest);
      then
        (c1,c2)::lst;
    // ignore empty strings
    case {""}::rest
      algorithm
        lst := makeTuple(rest);
      then
        lst;
    // ignore empty list
    case {}::rest
      algorithm
        lst := makeTuple(rest);
      then
        lst;
    // somthing case
    case bad::rest
      algorithm
        print("The following output from GraphViz OpenModelica assistant cannot be parsed:" +
            stringDelimitList(bad, ", ") +
            "\nExpected format from GrapViz: cref1|cref2#cref3|cref4#. Ignoring malformed input.\n");
        lst := makeTuple(rest);
      then
        lst;
  end match;
end makeTuple;

protected function printPotentialRootTuple
  input PotentialRoot potentialRoot;
  output String outStr;
algorithm
  outStr := match potentialRoot
    local
      ComponentRef cr;
      Real priority;
      String str;
    case (cr, priority)
      algorithm
        str := ComponentRef.toString(cr) + "(" + realString(priority) + ")";
      then str;
  end match;
end printPotentialRootTuple;

protected function buildRootedTable
  "Distances to the roots in the spanning tree, i.e. without the broken connections."
  input list<ComponentRef> roots;
  input FlatEdges connected;
  input NFOCConnectionGraph graph;
  output CrefIndexTable rooted;
protected
  CrefRootsTable table;
algorithm
  table := UnorderedMap.new<DefiniteRoots>(ComponentRef.hash, ComponentRef.isEqual);

  // Add branches and connections to table.
  List.map1_0(getBranches(graph), addBranches, table);
  List.map1_0(connected, addConnectionsRooted, table);

  // Get distance to root.
  rooted := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
  setRootDistance(roots, table, 0, {}, rooted);
end buildRootedTable;

protected function setRootDistance
  "Breadth-first walk from the roots."
  input list<ComponentRef> finalRoots;
  input CrefRootsTable table;
  input Integer distance;
  input list<ComponentRef> nextLevel;
  input CrefIndexTable rooted;
protected
  list<ComponentRef> level = finalRoots, next = nextLevel, neighbors;
  Integer dist = distance;
  ComponentRef cr;
algorithm
  while true loop
    if listEmpty(level) then
      if listEmpty(next) then
        return;
      end if;
      level := next;
      next := {};
      dist := dist + 1;
    else
      cr::level := level;
      if not UnorderedMap.contains(cr, rooted) then
        UnorderedMap.addNew(cr, dist, rooted);
        next := match UnorderedMap.get(cr, table)
          case SOME(neighbors) then listAppend(next, neighbors);
          else next;
        end match;
      end if;
    end if;
  end while;
end setRootDistance;

protected function addBranches
  input Edge edge;
  input CrefRootsTable table;
protected
  ComponentRef cref1,cref2;
algorithm
  (cref1,cref2) := edge;
  addConnectionRooted(cref1,cref2,table);
  addConnectionRooted(cref2,cref1,table);
end addBranches;

protected function addConnectionsRooted
  input FlatEdge connection;
  input CrefRootsTable table;
algorithm
  addConnectionRooted(connection.lhs,connection.rhs,table);
  addConnectionRooted(connection.rhs,connection.lhs,table);
end addConnectionsRooted;

protected function addConnectionRooted
  input ComponentRef cref1;
  input ComponentRef cref2;
  input CrefRootsTable table;

  function updateRooted
    input Option<DefiniteRoots> roots;
    input ComponentRef newRoot;
    output DefiniteRoots outRoots;
  algorithm
    outRoots := match roots
      case SOME(outRoots) then newRoot :: outRoots;
      else {newRoot};
    end match;
  end updateRooted;
algorithm
  UnorderedMap.addUpdate(cref1, function updateRooted(newRoot = cref2), table);
end addConnectionRooted;

protected function evalConnectionsOperatorsEqs
  input list<ComponentRef> inRoots;
  input CrefIndexTable rooted;
  input NFOCConnectionGraph graph;
  input output list<Equation> equations;
algorithm
  equations := list(Equation.mapExp(eq,
      function evaluateOperators(rooted = rooted, roots = inRoots, graph = graph, info = Equation.info(eq)))
    for eq in equations);
end evalConnectionsOperatorsEqs;

protected function evalConnectionsOperatorsVar
  input list<ComponentRef> roots;
  input CrefIndexTable rooted;
  input NFOCConnectionGraph graph;
  input output Variable var;
algorithm
  var.binding := Binding.mapExpShallow(var.binding,
    function evaluateOperators(rooted = rooted, roots = roots, graph = graph, info = var.info));
end evalConnectionsOperatorsVar;

function evaluateOperators
  "evaluation of Connections.rooted, Connections.isRoot, Connections.uniqueRootIndices
   - replaces all [Connections.]rooted calls by true or false depending on wheter branche frame_a or frame_b is closer to root
   - return true or false for Connections.isRoot operator if is a root or not
   - return an array of indices for Connections.uniqueRootIndices, see Modelica_StateGraph2
     See Modelica_StateGraph2:
      https://github.com/modelica/Modelica_StateGraph2 and
      https://trac.modelica.org/Modelica/ticket/984 and
      http://www.ep.liu.se/ecp/043/041/ecp09430108.pdf
     for a specification of this operator"
  input output Expression exp;
  input CrefIndexTable rooted;
  input list<ComponentRef> roots;
  input NFOCConnectionGraph graph;
  input SourceInfo info;
algorithm
  exp := Expression.map(exp,
    function evalConnectionsOperatorsHelper(rooted = rooted, roots = roots, graph = graph, info = info));
end evaluateOperators;

protected function evalConnectionsOperatorsHelper
"Helper function for evaluation of Connections.rooted, Connections.isRoot, Connections.uniqueRootIndices"
  input Expression exp;
  input CrefIndexTable rooted;
  input list<ComponentRef> roots;
  input NFOCConnectionGraph graph;
  input SourceInfo info;
  output Expression outExp;
algorithm
  outExp := match exp
    local
      Expression uroots, nodes, message, res;
      ComponentRef cref;
      Boolean result;
      list<Boolean> results;
      Edges branches;
      Call call;
      String str;
      Dimension dim;

    case Expression.CALL(call = call as Call.TYPED_CALL())
      then match identifyConnectionsOperator(Function.name(call.fn))
        // handle rooted - with zero size array or the normal call
        case ConnectionsOperator.ROOTED
          algorithm
            res := match call.arguments
              // zero size array TODO! FIXME! check how zero size arrays are handled in the NF
              case _ guard Expression.isEmptyArray(listHead(call.arguments))
                algorithm
                  if Flags.isSet(Flags.CGRAPH) then
                    print("- NFOCConnectionGraph.evalConnectionsOperatorsHelper: " + Expression.toString(exp) + " = false\n");
                  end if;
                then
                  Expression.BOOLEAN(false);

              // normal call
              case {Expression.CREF(cref = cref)}
                algorithm
                  // find partner in branches
                  branches := getBranches(graph);
                  cref := ComponentRef.stripIteratorSubscripts(cref);

                  try
                    result := elementRooted(cref, branches, rooted);
                  else
                    // an array of components in a for-equation, e.g. rooted(joint[$i].frame_a.R):
                    // the graph has its elements, which all have to agree
                    try
                      result :: results := list(elementRooted(c, branches, rooted) for c in componentElements(cref));
                      true := List.all(results, function boolEq(b2 = result));
                    else
                      str := ComponentRef.toString(cref);
                      Error.addSourceMessage(Error.OCG_MISSING_BRANCH, {str, str, str}, info);
                      result := false;
                    end try;
                  end try;

                  if Flags.isSet(Flags.CGRAPH) then
                    print("- NFOCConnectionGraph.evalConnectionsOperatorsHelper: " + Expression.toString(exp) + " = " + boolString(result) + "\n");
                  end if;
                then
                  Expression.BOOLEAN(result);
            end match;
          then
            res;

        // deal with Connections.isRoot - with zero size array and normal
        case ConnectionsOperator.IS_ROOT
          algorithm
            res := match call.arguments
              // zero size array TODO! FIXME! check how zero size arrays are handled in the NF
              case _ guard Expression.isEmptyArray(listHead(call.arguments))
                algorithm
                  if Flags.isSet(Flags.CGRAPH) then
                    print("- NFOCConnectionGraph.evalConnectionsOperatorsHelper: " + Expression.toString(exp) + " = false\n");
                  end if;
                then
                  Expression.BOOLEAN(false);

              // normal call
              case {Expression.CREF(cref = cref)}
                algorithm
                  cref := ComponentRef.stripIteratorSubscripts(cref);
                  result := List.isMemberOnTrue(cref, roots, ComponentRef.isEqual);
                  if Flags.isSet(Flags.CGRAPH) then
                    print("- NFOCConnectionGraph.evalConnectionsOperatorsHelper: " + Expression.toString(exp) + " = " + boolString(result) + "\n");
                  end if;
                then
                  Expression.BOOLEAN(result);
            end match;
          then
            res;

        // deal with Connections.uniqueRootIndices, TODO! FIXME! actually implement this
        case ConnectionsOperator.UNIQUE_ROOT_INDICES
          algorithm
            res := match call.arguments
              // normal call
              case {uroots,nodes,message}
                algorithm
                  if Flags.isSet(Flags.CGRAPH) then
                    print("- NFOCConnectionGraph.evalConnectionsOperatorsHelper: Connections.uniqueRootsIndices(" +
                      Expression.toString(uroots) + "," +
                      Expression.toString(nodes) + "," +
                      Expression.toString(message) + ")\n");
                  end if;

                  dim := Type.nthDimension(Expression.typeOf(uroots), 1);

                  if not Dimension.isKnown(dim) then
                    Error.addSourceMessage(Error.DIMENSION_NOT_KNOWN,
                      {Expression.toString(exp)}, info);
                    fail();
                  end if;
                then
                  Expression.fillArray(Dimension.size(dim), Expression.INTEGER(1)); // TODO! FIXME! actually implement this correctly
            end match;
          then
            res;

        else exp;
      end match;

    // no replacement needed
    else exp;
  end match;
end evalConnectionsOperatorsHelper;

protected function elementRooted
  "Connections.rooted of a connector, fails if it is not part of a branch."
  input ComponentRef cref;
  input Edges branches;
  input CrefIndexTable rooted;
  output Boolean result = getRooted(cref, getEdge(cref, branches), rooted);
end elementRooted;

protected function getRooted
  input ComponentRef cref1;
  input ComponentRef cref2;
  input CrefIndexTable rooted;
  output Boolean result;
protected
  Integer i1, i2;
algorithm
  try
    i1 := UnorderedMap.getOrFail(cref1, rooted);
    i2 := UnorderedMap.getOrFail(cref2, rooted);
    result := i1 < i2;
  else
    // in fail case return true
    result := true;
  end try;
end getRooted;

protected function getEdge
"return the Edge partner of a edge, fails if not found"
  input ComponentRef cr;
  input Edges edges;
  output ComponentRef ocr;
protected
  ComponentRef cref1, cref2;
algorithm
  for edge in edges loop
    (cref1, cref2) := edge;

    if ComponentRef.isEqual(cr, cref1) then
      ocr := cref2;
      return;
    elseif ComponentRef.isEqual(cr, cref2) then
      ocr := cref1;
      return;
    end if;
  end for;

  fail();
end getEdge;

protected function printConnectionStr
"prints the connection str"
  input FlatEdge edge;
  input String ty;
  output String outStr;
algorithm
  outStr := ty + "(" + ComponentRef.toString(edge.lhs) + ", " + ComponentRef.toString(edge.rhs) + ")";
end printConnectionStr;

protected function printEdges
"Prints a list of edges to stdout."
  input Edges inEdges;
algorithm
  () := match inEdges
    local
      ComponentRef c1, c2;
      Edges tail;

    case {} then ();
    case (c1, c2) :: tail
      algorithm
        print("    ");
        print(ComponentRef.toString(c1));
        print(" -- ");
        print(ComponentRef.toString(c2));
        print("\n");
        printEdges(tail);
      then ();
  end match;
end printEdges;

protected function printFlatEdges
"Prints a list of dae edges to stdout."
  input FlatEdges inEdges;
algorithm
  for edge in inEdges loop
    print("    ");
    print(ComponentRef.toString(edge.lhs));
    print(" -- ");
    print(ComponentRef.toString(edge.rhs));
    print("\n");
  end for;
end printFlatEdges;

protected function printNFOCConnectionGraph
  "Prints the content of NFOCConnectionGraph structure."
  input NFOCConnectionGraph inGraph;
algorithm
  () := match inGraph
    local
      FlatEdges connections;
      Edges branches;

    case GRAPH(connections = connections, branches = branches)
      algorithm
        print("Connections:\n");
        printFlatEdges(connections);
        print("Branches:\n");
        printEdges(branches);
      then ();
  end match;
end printNFOCConnectionGraph;

protected function getDefiniteRoots
"Accessor for NFOCConnectionGraph.definiteRoots."
  input NFOCConnectionGraph inGraph;
  output DefiniteRoots outResult;
algorithm
  outResult := match inGraph
    local
      DefiniteRoots result;
    case GRAPH(definiteRoots = result) then result;
  end match;
end getDefiniteRoots;

protected function getUniqueRoots
"Accessor for NFOCConnectionGraph.uniqueRoots."
  input NFOCConnectionGraph inGraph;
  output UniqueRoots outResult;
algorithm
  outResult := match inGraph
    local
      UniqueRoots result;
    case GRAPH(uniqueRoots = result) then result;
  end match;
end getUniqueRoots;

protected function getPotentialRoots
"Accessor for NFOCConnectionGraph.potentialRoots."
  input NFOCConnectionGraph inGraph;
  output PotentialRoots outResult;
algorithm
  outResult := match inGraph
    local PotentialRoots result;
    case GRAPH(potentialRoots = result) then result;
  end match;
end getPotentialRoots;

protected function getBranches
"Accessor for NFOCConnectionGraph.branches."
  input NFOCConnectionGraph inGraph;
  output Edges outResult;
algorithm
  outResult := match inGraph
    local Edges result;
    case GRAPH(branches = result) then result;
  end match;
end getBranches;

protected function getConnections
"Accessor for NFOCConnectionGraph.connections."
  input NFOCConnectionGraph inGraph;
  output FlatEdges outResult;
algorithm
  outResult := match inGraph
    local FlatEdges result;
    case GRAPH(connections = result) then result;
  end match;
end getConnections;

function merge
"merge two NFOCConnectionGraphs"
  input NFOCConnectionGraph inGraph1;
  input NFOCConnectionGraph inGraph2;
  output NFOCConnectionGraph outGraph;
algorithm
  outGraph := match(inGraph1, inGraph2)
    local
      Boolean updateGraph, updateGraph1, updateGraph2;
      DefiniteRoots definiteRoots, definiteRoots1, definiteRoots2;
      UniqueRoots uniqueRoots, uniqueRoots1, uniqueRoots2;
      PotentialRoots potentialRoots, potentialRoots1, potentialRoots2;
      Edges branches, branches1, branches2;
      FlatEdges connections, connections1, connections2;

    // left is empty, return right
    case (_, GRAPH(definiteRoots = {},potentialRoots = {},uniqueRoots = {},branches = {},connections = {}))
      then
        inGraph1;

    // right is empty, return left
    case (GRAPH(definiteRoots = {},potentialRoots = {},uniqueRoots = {},branches = {},connections = {}), _)
      then
        inGraph2;

    // they are equal, return any
    case (_, _) guard valueEq(inGraph1, inGraph2)
      then
        inGraph1;

    // they are NOT equal, merge them
    case (GRAPH(updateGraph = updateGraph1, definiteRoots = definiteRoots1, potentialRoots = potentialRoots1, uniqueRoots=uniqueRoots1,
                branches = branches1, connections = connections1),
          GRAPH(updateGraph = updateGraph2, definiteRoots = definiteRoots2, potentialRoots = potentialRoots2, uniqueRoots=uniqueRoots2,
                branches = branches2,connections = connections2))
      algorithm
        if Flags.isSet(Flags.CGRAPH) then
          Debug.trace("- NFOCConnectionGraph.merge()\n");
        end if;
        updateGraph    := boolOr(updateGraph1, updateGraph2);
        definiteRoots  := List.union(definiteRoots1, definiteRoots2);
        potentialRoots := List.union(potentialRoots1, potentialRoots2);
        uniqueRoots    := List.union(uniqueRoots1, uniqueRoots2);
        branches       := List.union(branches1, branches2);
        connections    := List.union(connections1, connections2);
      then
        GRAPH(updateGraph,definiteRoots,potentialRoots,uniqueRoots,branches,connections);
  end match;
end merge;

/***********************************************************************************************************************/
/******************************************* GraphViz generation *******************************************************/
/***********************************************************************************************************************/

protected function graphVizEdge
  input  Edge inEdge;
  output String out;
algorithm
  out := match inEdge
    local ComponentRef c1, c2; String strEdge;
    case (c1, c2)
      algorithm
        strEdge := "\"" + ComponentRef.toString(c1) + "\" -- \"" + ComponentRef.toString(c2) + "\"" +
        " [color = blue, dir = \"none\", fontcolor=blue, label = \"branch\"];\n\t";
      then strEdge;
  end match;
end graphVizEdge;

protected function graphVizFlatEdge
  input  FlatEdge edge;
  input  FlatEdges inBrokenFlatEdges;
  output String out;
protected
  String sc1, sc2, label, labelFontSize, decorate, color, style, fontColor;
  Boolean isBroken;
algorithm
  isBroken := List.isMemberOnTrue(edge, inBrokenFlatEdges, FlatEdgeIsEqual);
  label := if isBroken then "[[broken connect]]" else "connect";
  color := if isBroken then "red" else "green";
  style := if isBroken then "\"bold, dashed\"" else "solid";
  decorate := boolString(isBroken);
  fontColor := if isBroken then "red" else "green";
  labelFontSize := if isBroken then "labelfontsize = 20.0, " else "";
  sc1 := ComponentRef.toString(edge.lhs);
  sc2 := ComponentRef.toString(edge.rhs);
  out := stringAppendList({
    "\"", sc1, "\" -- \"", sc2, "\" [",
    "dir = \"none\", ",
    "style = ", style,  ", ",
    "decorate = ", decorate,  ", ",
    "color = ", color ,  ", ",
    labelFontSize,
    "fontcolor = ", fontColor ,  ", ",
    "label = \"", label ,"\"",
    "];\n\t"});
end graphVizFlatEdge;

protected function FlatEdgeIsEqual
  input FlatEdge inEdge1;
  input FlatEdge inEdge2;
  output Boolean isEqual;
algorithm
  isEqual := ComponentRef.isEqual(inEdge1.lhs, inEdge2.lhs) and
             ComponentRef.isEqual(inEdge1.rhs, inEdge2.rhs);
end FlatEdgeIsEqual;

protected function graphVizDefiniteRoot
  input  DefiniteRoot  inDefiniteRoot;
  input  DefiniteRoots inFinalRoots;
  output String out;
algorithm
  out := match inDefiniteRoot
    local ComponentRef c; String strDefiniteRoot; Boolean isSelectedRoot;
    case c
      algorithm
        isSelectedRoot := List.isMemberOnTrue(c, inFinalRoots, ComponentRef.isEqual);
        strDefiniteRoot := "\"" + ComponentRef.toString(c) + "\"" +
           " [fillcolor = red, rank = \"source\", label = " + "\"" + ComponentRef.toString(c) + "\", " +
           (if isSelectedRoot then "shape=polygon, sides=8, distortion=\"0.265084\", orientation=26, skew=\"0.403659\"" else "shape=box") +
           "];\n\t";
      then strDefiniteRoot;
  end match;
end graphVizDefiniteRoot;

protected function graphVizPotentialRoot
  input  PotentialRoot inPotentialRoot;
  input  DefiniteRoots inFinalRoots;
  output String out;
algorithm
  out := match inPotentialRoot
    local ComponentRef c; Real priority; String strPotentialRoot; Boolean isSelectedRoot;
    case (c, priority)
      algorithm
        isSelectedRoot := List.isMemberOnTrue(c, inFinalRoots, ComponentRef.isEqual);
        strPotentialRoot := "\"" + ComponentRef.toString(c) + "\"" +
           " [fillcolor = orangered, rank = \"min\" label = " + "\"" + ComponentRef.toString(c) + "\\n" + realString(priority) + "\", " +
           (if isSelectedRoot then "shape=ploygon, sides=7, distortion=\"0.265084\", orientation=26, skew=\"0.403659\"" else "shape=box") +
           "];\n\t";
      then strPotentialRoot;
  end match;
end graphVizPotentialRoot;

protected function generateGraphViz
"@author: adrpo
  Generate a graphviz file out of the connection graph"
  input String modelNameQualified;
  input DefiniteRoots definiteRoots;
  input PotentialRoots potentialRoots;
  input UniqueRoots uniqueRoots;
  input Edges branches;
  input FlatEdges connections;
  input DefiniteRoots finalRoots;
  input FlatEdges broken;
  output String brokenConnectsViaGraphViz;
protected
  String fileName, i, nrDR, nrPR, nrUR, nrBR, nrCO, nrFR, nrBC, timeStr,  infoNodeStr;
  Real tStart, tEnd, t;
  IOStream.IOStream graphVizStream;
  list<String> infoNode;
algorithm
  // don't do anything if we don't have -d=cgraphGraphVizFile or -d=cgraphGraphVizShow
  if not (Flags.isSet(Flags.CGRAPH_GRAPHVIZ_FILE) or Flags.isSet(Flags.CGRAPH_GRAPHVIZ_SHOW)) then
    brokenConnectsViaGraphViz := "";
    return;
  end if;

  tStart := clock();
  i := "\t";
  fileName := stringAppend(modelNameQualified, ".gv");
  // create a stream
  graphVizStream := IOStream.create(fileName, IOStream.LIST());
  nrDR := intString(listLength(definiteRoots));
  nrPR := intString(listLength(potentialRoots));
  nrUR := intString(listLength(uniqueRoots));
  nrBR := intString(listLength(branches));
  nrCO := intString(listLength(connections));
  nrFR := intString(listLength(finalRoots));
  nrBC := intString(listLength(broken));

  infoNode :=
  {
    "// Generated by OpenModelica.\n",
    "// Overconstrained connection graph for model:\n//    ", modelNameQualified, "\n",
    "//\n",
    "// Summary:\n",
    "//   Roots:              ", nrDR, "\n",
    "//   Potential Roots:    ", nrPR, "\n",
    "//   Unique Roots:       ", nrUR, "\n",
    "//   Branches:           ", nrBR, "\n",
    "//   Connections:        ", nrCO, "\n",
    "//   Final Roots:        ", nrFR, "\n",
    "//   Broken Connections: ", nrBC, "\n"
  };
  infoNodeStr := stringAppendList(infoNode);
  // replace \n with \\l (left align), replace \t with " "
  infoNodeStr := System.stringReplace(infoNodeStr, "\n", "\\l"); infoNodeStr := System.stringReplace(infoNodeStr, "\t", " ");
  // replace / with ""
  infoNodeStr := System.stringReplace(infoNodeStr, "/", "");

  // output header
  graphVizStream := IOStream.appendList(graphVizStream,infoNode);
  // output command to be used
  // output graphviz header
  graphVizStream := IOStream.appendList(graphVizStream,{"\n\n"});
  graphVizStream := IOStream.appendList(graphVizStream, {"graph \"", modelNameQualified, "\"\n{\n\n"});

  // output global settings
  graphVizStream := IOStream.appendList(graphVizStream, {i, "overlap=false;\n"});
  graphVizStream := IOStream.appendList(graphVizStream, {i, "layout=dot;\n\n"});

  // output settings for nodes
  graphVizStream := IOStream.appendList(graphVizStream, {i, "node [",
     "fillcolor = \"lightsteelblue1\", ",
     "shape = box, ",
     "style = \"bold, filled\", ",
     "rank = \"max\"","]\n\n"});
  // output settings for edges
  graphVizStream := IOStream.appendList(graphVizStream, {i, "edge [",
     "color = \"black\", ",
     "style = bold",
     "]\n\n"});

  // output summary node
  graphVizStream := IOStream.appendList(graphVizStream, {i, "graph [fontsize=20, fontname = \"Courier Bold\" label= \"\\n\\n", infoNodeStr, "\", size=\"6,6\"];\n", i});

  // output definite roots
  graphVizStream := IOStream.appendList(graphVizStream, {"\n", i, "// Definite Roots (Connections.root)", "\n", i});
  graphVizStream := IOStream.appendList(graphVizStream, List.map1(definiteRoots, graphVizDefiniteRoot, finalRoots));
  // output potential roots
  graphVizStream := IOStream.appendList(graphVizStream, {"\n", i, "// Potential Roots (Connections.potentialRoot)", "\n", i});
  graphVizStream := IOStream.appendList(graphVizStream, List.map1(potentialRoots, graphVizPotentialRoot, finalRoots));

  // output branches
  graphVizStream := IOStream.appendList(graphVizStream, {"\n", i, "// Branches (Connections.branch)", "\n", i});
  graphVizStream := IOStream.appendList(graphVizStream, List.map(branches, graphVizEdge));

  // output connections
  graphVizStream := IOStream.appendList(graphVizStream, {"\n", i, "// Connections (connect)", "\n", i});
  graphVizStream := IOStream.appendList(graphVizStream, List.map1(connections, graphVizFlatEdge, broken));

  // output graphviz footer
  graphVizStream := IOStream.appendList(graphVizStream, {"\n}\n"});
  tEnd := clock();
  t := tEnd - tStart;
  timeStr := realString(t);
  graphVizStream := IOStream.appendList(graphVizStream, {"\n\n\n// graph generation took: ", timeStr, " seconds\n"});
  System.writeFile(fileName, IOStream.string(graphVizStream));
  print("GraphViz with connection graph for model: " + modelNameQualified + " was writen to file: " + fileName + "\n");
  brokenConnectsViaGraphViz := showGraphViz(fileName, modelNameQualified);
end generateGraphViz;

protected function showGraphViz
  input String fileNameGraphViz;
  input String modelNameQualified;
  output String brokenConnectsViaGraphViz;
protected
  String leftyCMD, fileNameTraceRemovedConnections, omhome;
  Integer leftyExitStatus;
algorithm
  // do not start graphviz if we don't have -d=cgraphGraphVizShow
  if not Flags.isSet(Flags.CGRAPH_GRAPHVIZ_SHOW) then
    brokenConnectsViaGraphViz := "";
    return;
  end if;

  fileNameTraceRemovedConnections := modelNameQualified + "_removed_connections.txt";
  print("Tyring to start GraphViz *lefty* to visualize the graph. You need to have lefty in your PATH variable\n");
  print("Make sure you quit GraphViz *lefty* via Right Click->quit to be sure the process will be exited.\n");
  print("If you quit the GraphViz *lefty* window via X, please kill the process in task manager to continue.\n");
  omhome := Settings.getInstallationDirectoryPath();
  omhome := System.stringReplace(omhome, "\"", "");
  // omhome = System.stringReplace(omhome, "\\", "/");

  // create a lefty command and execute it
  leftyCMD := "load('" + omhome + "/share/omc/scripts/openmodelica.lefty');" + "openmodelica.init();openmodelica.createviewandgraph('" +
      fileNameGraphViz + "','file',null,null);txtview('off');";
  print("Running command: " + "lefty -e " + leftyCMD + " > " + fileNameTraceRemovedConnections + "\n");
  // execute lefty
  leftyExitStatus := System.systemCall("lefty -e " + leftyCMD, fileNameTraceRemovedConnections);
  // show the exit status
  print("GraphViz *lefty* exited with status:" + intString(leftyExitStatus) + "\n");
  brokenConnectsViaGraphViz := System.readFile(fileNameTraceRemovedConnections);
  print("GraphViz OpenModelica assistant returned the following broken connects: " + brokenConnectsViaGraphViz + "\n");
end showGraphViz;

function removeBrokenConnects
"@author adrpo:
 this function removes the BROKEN connects from the equation list
 and keeps the CONNECTED ones."
  input list<Equation> inEquations;
  input FlatEdges inConnected;
  input FlatEdges inBroken;
  input IsDeletedFn isDeleted;
  output list<Equation> outEquations;
algorithm
  outEquations := match inBroken
    local
      ComponentRef lhs, rhs;
      list<Equation> eql = {};
      Boolean isThere = false;
      String str;
      DAE.ElementSource source;

    // if we have no broken then we don't care!
    case {} then inEquations;

    // if we have nothing toRemove then we don't care!
    case _
      algorithm
        for eq in inEquations loop
          eql := match eq
            case Equation.CONNECT(lhs = Expression.CREF(ty = _, cref = lhs),
                                  rhs = Expression.CREF(ty = _, cref = rhs), source = source)
              algorithm
                if not (isDeleted(lhs) or isDeleted(rhs)) then
                  // check for equality
                  isThere := false;
                  for b in inBroken loop
                    if ComponentRef.isEqual(b.lhs, lhs) and ComponentRef.isEqual(b.rhs, rhs) or
                       ComponentRef.isEqual(b.rhs, lhs) and ComponentRef.isEqual(b.lhs, rhs)
                    then
                      isThere := true;
                      break;
                    end if;
                  end for;
                end if;
                if not isThere then
                 eql := eq :: eql;
                end if;
              then
                eql;

            else eq :: eql;
          end match;

        end for;

        eql := listReverseInPlace(eql);

        if Flags.isSet(Flags.CGRAPH)
        then
          str := "";
          for b in inBroken loop
            str := str + "connect(" +
              ComponentRef.toString(b.lhs) + ", " +
              ComponentRef.toString(b.rhs) + ")\n";
          end for;
          print("- NFOCConnectionGraph.removeBrokenConnects:\n" + str + "\n");
        end if;
      then
        eql;

  end match;
end removeBrokenConnects;

function identifyConnectionsOperator
  input Absyn.Path functionName;
  output ConnectionsOperator call;
algorithm
  call := match functionName
    local
      String name;

    case Absyn.QUALIFIED(name = "Connections", path = Absyn.IDENT(name = name))
      then match name
        case "branch" then ConnectionsOperator.BRANCH;
        case "root" then ConnectionsOperator.ROOT;
        case "potentialRoot" then ConnectionsOperator.POTENTIAL_ROOT;
        case "isRoot" then ConnectionsOperator.IS_ROOT;
        case "rooted" then ConnectionsOperator.ROOTED;
        case "uniqueRoot" then ConnectionsOperator.UNIQUE_ROOT;
        case "uniqueRootIndices" then ConnectionsOperator.UNIQUE_ROOT_INDICES;
        else ConnectionsOperator.NOT_OPERATOR;
      end match;

    case Absyn.IDENT(name = "rooted") then ConnectionsOperator.ROOTED;
    else ConnectionsOperator.NOT_OPERATOR;
  end match;
end identifyConnectionsOperator;

function newCrefCrefTable
  output CrefCrefTable table;
algorithm
  table := UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
end newCrefCrefTable;

annotation(__OpenModelica_Interface="nf_frontend");
end NFOCConnectionGraph;

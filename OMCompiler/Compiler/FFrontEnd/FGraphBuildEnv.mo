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

encapsulated package FGraphBuildEnv
" file:        FGraphBuildEnv.mo
  package:     FGraphBuildEnv
  description: A node builder for Modelica constructs


  This module builds nodes out of SCode.
  The only difference between this and FGraphBuild.mo is that
  it doesn't expand all nodes and is better suited for usage
  in the old instantiation.
"

public import Absyn;
public import SCode;
public import FCore;
public import FNode;
public import FGraph;
public import DAE;
public
type Name = FCore.Name;
type Id = FCore.Id;
type Seq = FCore.Seq;
type Next = FCore.Next;
type Node = FCore.Node;
type Data = FCore.Data;
type Kind = FCore.Kind;
type Ref = FCore.Ref;
type Refs = FCore.Refs;
type Children = FCore.Children;
type Parents = FCore.Parents;
type ImportTable = FCore.ImportTable;
type Extra = FCore.Extra;
type Visited = FCore.Visited;
type Import = FCore.Import;
type Graph = FCore.Graph;
type Scope = FCore.Scope;

protected
import SCodeInstUtil;
import Util;

public function mkProgramGraph
"builds nodes out of classes"
  input SCode.Program inProgram;
  input Kind inKind;
  input output Graph graph;
protected
  Ref topRef;
algorithm
  topRef := FGraph.top(graph);

  for cls in inProgram loop
    graph := mkClassGraph(cls, topRef, inKind, graph, true);
  end for;
end mkProgramGraph;

protected function mkClassGraph
"Extends the graph with a class."
  input SCode.Element inClass;
  input Ref inParentRef;
  input Kind inKind;
  input Graph inGraph;
  input Boolean checkDuplicate = false;
  output Graph outGraph;
algorithm
  outGraph := match(inClass, inGraph)
    local
      Graph g;

    // class (we don't care here if is replaceable or not we can get that from the class)
    case (SCode.CLASS(), g)
      algorithm
        g := mkClassNode(inClass, DAE.NOPRE(), DAE.NOMOD(), inParentRef,
          inKind, g, checkDuplicate);
      then
        g;

  end match;
end mkClassGraph;

public function mkClassNode
  input SCode.Element inClass;
  input DAE.Prefix inPrefix;
  input DAE.Mod inMod;
  input Ref inParentRef;
  input Kind inKind;
  input Graph inGraph;
  input Boolean checkDuplicate = false;
  output Graph outGraph;
algorithm
  outGraph := match inGraph
    local
      SCode.Element cls;
      String name;
      Graph g;
      Node n;
      Ref nr;

    case g
      algorithm
        cls := SCodeInstUtil.expandEnumerationClass(inClass);
        SCode.CLASS(name = name) := cls;
        (g, n) := FGraph.node(g, name, {inParentRef}, FCore.CL(cls, inPrefix, inMod, inKind, FCore.CLS_UNTYPED()));
        nr := FNode.toRef(n);
        FNode.addChildRef(inParentRef, name, nr, checkDuplicate);
        // g = mkRefNode(FNode.refNodeName, {}, nr, g);
      then
        g;

  end match;
end mkClassNode;

public function mkCompNode
"Extends the graph with a component"
  input SCode.Element inComp;
  input Ref inParentRef;
  input Kind inKind;
  input Graph inGraph;
  output Graph outGraph;
protected
  String name;
  Graph g;
  Node n;
  Ref nr;
  SCode.Mod m;
  Option<Absyn.Exp> cnd;
  Absyn.ArrayDim ad;
  Absyn.TypeSpec ts;
  Data nd;
  DAE.Var i;
algorithm
  SCode.COMPONENT(name = name, attributes = SCode.ATTR(arrayDims = ad), typeSpec = ts, modifications = m, condition = cnd) := inComp;
  (nd, i) := FNode.element2Data(inComp, inKind);
  (g, n) := FGraph.node(inGraph, name, {inParentRef}, nd);
  nr := FNode.toRef(n);
  FNode.addChildRef(inParentRef, name, nr);
  // add instance node
  g := mkInstNode(i, nr, g);
  // add ref node
  g := mkRefNode(FNode.refNodeName, {}, nr, g);
  outGraph := g;
end mkCompNode;

public function mkInstNode
"Extends the graph with an inst node"
  input DAE.Var inVar;
  input Ref inParentRef;
  input Graph inGraph;
  output Graph outGraph;
protected
  Ref nr;
  Node n;
  Graph g;
algorithm
  (g, n) := FGraph.node(inGraph, FNode.itNodeName, {inParentRef}, FCore.IT(inVar));
  nr := FNode.toRef(n);
  FNode.addChildRef(inParentRef, FNode.itNodeName, nr);
  outGraph := g;
end mkInstNode;

public function mkTypeNode
  input list<DAE.Type> inTypes "the types to add";
  input Ref inParentRef;
  input Name inName "name to search for";
  input Graph inGraph;
  output Graph outGraph;
algorithm
  outGraph := matchcontinue inGraph
    local
      Ref nr, pr;
      Option<Name> name;
      Node n;
      Graph g;

    // type node present, update
    case _
      algorithm
        // search in the parent node for a child with name FNode.tyNodeName
        pr := FNode.child(inParentRef, FNode.tyNodeName);
        // search for the given name in FNode.tyNodeName
        nr := FNode.child(pr, inName);
        FNode.addTypesToRef(nr, inTypes);
      then
        inGraph;

    // type node not present, add
    case g
      algorithm
        // search in the parent node for a child with name FNode.tyNodeName
        failure(FNode.child(inParentRef, FNode.tyNodeName));
        // add it
        (g, n) := FGraph.node(g, FNode.tyNodeName, {inParentRef}, FCore.ND(NONE()));
        pr := FNode.toRef(n);
        FNode.addChildRef(inParentRef, FNode.tyNodeName, pr);
        (g, n) := FGraph.node(g, inName, {pr}, FCore.FT(inTypes));
        nr := FNode.toRef(n);
        FNode.addChildRef(pr, inName, nr);
      then
        g;

    // type node present, but inName not present in it
    case g
      algorithm
        // search in the parent node for a child with name FNode.tyNodeName
        pr := FNode.child(inParentRef, FNode.tyNodeName);
        failure(FNode.child(pr, inName));
        // add it
        (g, n) := FGraph.node(g, inName, {pr}, FCore.FT(inTypes));
        nr := FNode.toRef(n);
        FNode.addChildRef(pr, inName, nr);
      then
        g;

    else
      algorithm
        pr := FGraph.top(inGraph);
        print("FGraphBuildEnv.mkTypeNode: Error making type node: " + inName +
              " in parent: " + FNode.name(FNode.fromRef(pr)) + "\n");
      then
        inGraph;

  end matchcontinue;
end mkTypeNode;

public function mkRefNode
  input Name inName;
  input Scope inTargetScope;
  input Ref inParentRef;
  input Graph inGraph;
  output Graph outGraph;
algorithm
  outGraph := match inGraph
    local
      Node n;
      Ref rn;
      Graph g;

    case g
      algorithm
        (g, n) := FGraph.node(g, inName, {inParentRef}, FCore.REF(inTargetScope));
        // make a ref
        rn := FNode.toRef(n);
        // add the ref node
        FNode.addChildRef(inParentRef, inName, rn);
      then
        g;

  end match;
end mkRefNode;

annotation(__OpenModelica_Interface="frontend");
end FGraphBuildEnv;

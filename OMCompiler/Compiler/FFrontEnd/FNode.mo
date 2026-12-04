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

encapsulated package FNode
" file:        FNode.mo
  package:     FNode
  description: A node structure to hold Modelica constructs


  This module builds nodes out of SCode
"

// public imports
public
import Absyn;
import AbsynUtil;
import DAE;
import SCode;
import FCore;
import Mutable;
import MutableWeak;

// protected imports
protected
import Error;
import List;
import SCodeUtil;

public
type Name = FCore.Name;
type Names = FCore.Names;
type Id = FCore.Id;
type Seq = FCore.Seq;
type Next = FCore.Next;
type Node = FCore.Node;
type Data = FCore.Data;
type Kind = FCore.Kind;
type Ref = FCore.Ref;
type Refs = FCore.Refs;
import FCore.RefTree;
type Children = FCore.Children;
type Parents = FCore.Parents;
type Scope = FCore.Scope;
type ImportTable = FCore.ImportTable;
type Graph = FCore.Graph;
type Extra = FCore.Extra;
type Visited = FCore.Visited;
type Import = FCore.Import;

constant Name extendsPrefix  = "$ext_" "prefix of the extends node";

constant Name topNodeName = "$top";

// these names are used mostly for edges in the graph
// the edges are saved inside the AvlTree ("name", Ref)
constant Name tyNodeName     = "$ty" "type node";
constant Name ftNodeName     = "$ft" "function types node";
constant Name refNodeName    = "$ref" "reference node";
constant Name modNodeName    = "$mod" "modifier node";
constant Name bndNodeName    = "$bnd" "binding node";
constant Name cndNodeName    = "$cnd" "conditional component condition";
constant Name dimsNodeName   = "$dims" "dimensions node";
constant Name tydimsNodeName = "$tydims" "type dimensions node";
constant Name subsNodeName   = "$subs" "cref subscripts";
constant Name ccNodeName     = "$cc" "constrain class node";
constant Name eqNodeName     = "$eq" "equation";
constant Name ieqNodeName    = "$ieq" "initial equation";
constant Name alNodeName     = "$al" "algorithm";
constant Name ialNodeName    = "$ial" "initial algorithm";
constant Name optNodeName    = "$opt" "optimization node";
constant Name edNodeName     = "$ed" "external declaration node";
constant Name forNodeName    = "$for" "scope for for-iterators";
constant Name matchNodeName  = "$match" "scope for match exps";
constant Name cloneNodeName  = "$clone" "clone of the reference node";
constant Name origNodeName   = "$original" "the original of the clone";
constant Name feNodeName     = "$functionEvaluation" "a node for function evaluation";
constant Name duNodeName     = "$definedUnits" "a node for storing defined units";
constant Name veNodeName     = "$ve" "a node for storing references to instance component";
constant Name imNodeName     = "$imp" "an node holding the import table";
constant Name itNodeName     = "$it" "an node holding the instance information DAE.Var";
constant Name assertNodeName = "$assert" "an assersion node";
constant Name statusNodeName = "$status" "an status node";

public function toRef
"@author: adrpo
 turns a node into a ref"
  input Node inNode;
  output Ref outRef;
algorithm
  outRef := Mutable.create(inNode);
end toRef;

public function fromRef
"@author: adrpo
 turns a ref into a node"
  input Ref inRef;
  output Node outNode;
algorithm
  outNode := Mutable.access(inRef);
end fromRef;

public function updateRef
"@author: adrpo
 sets a node into a ref"
  input Ref inRef;
  input Node inNode;
  output Ref outRef;
algorithm
  Mutable.update(inRef, inNode);
  outRef := inRef;
end updateRef;

public function id
  input Node inNode;
  output Id id;
algorithm
  FCore.N(id = id) := inNode;
end id;

public function parents
  "The parents as owning references. They are stored weakly (see FCore.Node.N),
   so this upgrades; it fails if a parent is already gone, which would mean the
   node outlived the graph that owns it.

   Rebuilds the list, so prefer originalParent/contextualParent — every caller
   so far wants only one end of it."
  input Node inNode;
  output Parents p;
protected
  FCore.WeakParents w;
algorithm
  FCore.N(parents = w) := inNode;
  p := list(MutableWeak.upgrade(r) for r in w);
end parents;

public function originalParent
  "The original parent (the last one), without rebuilding the parent list."
  input Node inNode;
  output Ref r;
protected
  FCore.WeakParents w;
algorithm
  FCore.N(parents = w) := inNode;
  r := MutableWeak.upgrade(List.last(w));
end originalParent;

public function refOriginalParent
  input Ref inRef;
  output Ref r;
algorithm
  r := originalParent(fromRef(inRef));
end refOriginalParent;

public function hasParents
  input Node inNode;
  output Boolean b;
protected
  FCore.WeakParents w;
algorithm
  // Deliberately does not upgrade: only the count matters here.
  FCore.N(parents = w) := inNode;
  b := not listEmpty(w);
end hasParents;

public function new
  input Name inName;
  input Id inId;
  input Parents inParents;
  input Data inData;
  output Node node;
algorithm
  node := FCore.N(inName, inId, list(MutableWeak.downgrade(r) for r in inParents), RefTree.new(), inData);
end new;

public function addChildRef
  input Ref inParentRef;
  input Name inName;
  input Ref inChildRef;
  input Boolean checkDuplicate = false;
protected
  Name n;
  Integer i;
  FCore.WeakParents p;
  Children c;
  Data d;
  Ref parent;
algorithm
  FCore.N(n, i, p, c, d) := fromRef(inParentRef);
  c := RefTree.add(c, inName, inChildRef,
    if checkDuplicate then printElementConflictError else RefTree.addConflictReplace);
  parent := updateRef(inParentRef, FCore.N(n, i, p, c, d));
end addChildRef;

protected function printElementConflictError
  input Ref newRef;
  input Ref oldRef;
  input RefTree.Key name;
  output Ref dummy;
protected
  SourceInfo info1, info2;
algorithm
  info1 := SCodeUtil.elementInfo(FNode.getElementFromRef(newRef));
  info2 := SCodeUtil.elementInfo(FNode.getElementFromRef(oldRef));
  Error.addMultiSourceMessage(Error.DOUBLE_DECLARATION_OF_ELEMENTS, {name}, {info2, info1});
  fail();
end printElementConflictError;

public function addTypesToRef
  input Ref ref;
  input list<DAE.Type> inTys;
protected
  Name n;
  Integer id;
  FCore.WeakParents p;
  Children c;
  list<DAE.Type> tys;
  Ref r;
algorithm
  FCore.N(n, id, p, c, FCore.FT(tys)) := fromRef(ref);
  tys := List.unique(listAppend(inTys, tys));
  // A type-only instantiation cannot run the body analysis that marks a
  // function no-return, so it yields a returning variant, while a full
  // instantiation yields the no-return variant. Both would otherwise be kept
  // here (they differ only in the NoReturn marker), leaving two types for a
  // single function and breaking single-type function lookups. Drop the
  // returning variant when a no-return variant of the same function is present.
  tys := list(t for t guard not isReturningFunctionWithNoReturnVariant(t, tys) in tys);
  // update the child
  r := updateRef(ref, FCore.N(n, id, p, c, FCore.FT(tys)));
end addTypesToRef;

protected function isReturningFunctionWithNoReturnVariant
  "True if ty is a returning function type for which the list also holds an
   otherwise identical no-return function type."
  input DAE.Type ty;
  input list<DAE.Type> tys;
  output Boolean b;
algorithm
  b := match ty
    case DAE.T_FUNCTION(functionAttributes = DAE.FUNCTION_ATTRIBUTES(noReturn = DAE.NoReturn.RETURNS))
      then List.isMemberOnTrue(ty, tys, isNoReturnVariantOf);
    else false;
  end match;
end isReturningFunctionWithNoReturnVariant;

protected function isNoReturnVariantOf
  "True if cand is a no-return function type equal to the given returning
   function type apart from the NoReturn marker."
  input DAE.Type returning;
  input DAE.Type cand;
  output Boolean b;
algorithm
  b := match (returning, cand)
    local
      list<DAE.FuncArg> fargs1, fargs2;
      DAE.Type ret1, ret2;
      Absyn.Path path1, path2;
      DAE.FunctionAttributes attr1, attr2;
    case (DAE.T_FUNCTION(fargs1, ret1, attr1, path1),
          DAE.T_FUNCTION(fargs2, ret2, attr2 as DAE.FUNCTION_ATTRIBUTES(noReturn = DAE.NoReturn.NORETURN), path2))
      then AbsynUtil.pathEqual(path1, path2) and valueEq(ret1, ret2)
       and valueEq(fargs1, fargs2) and functionAttributesEqualModNoReturn(attr1, attr2);
    else false;
  end match;
end isNoReturnVariantOf;

protected function functionAttributesEqualModNoReturn
  "Compares two function attribute records ignoring their NoReturn marker."
  input DAE.FunctionAttributes a1;
  input DAE.FunctionAttributes a2;
  output Boolean equal;
algorithm
  equal := match (a1, a2)
    local
      DAE.InlineType inl1, inl2;
      Boolean omp1, omp2, fp1, fp2;
      DAE.Purity pu1, pu2;
      DAE.FunctionBuiltin bi1, bi2;
      DAE.FunctionParallelism par1, par2;
    case (DAE.FUNCTION_ATTRIBUTES(inl1, omp1, pu1, fp1, bi1, par1, _),
          DAE.FUNCTION_ATTRIBUTES(inl2, omp2, pu2, fp2, bi2, par2, _))
      then valueEq(inl1, inl2) and valueEq(omp1, omp2) and valueEq(pu1, pu2)
       and valueEq(fp1, fp2) and valueEq(bi1, bi2) and valueEq(par1, par2);
  end match;
end functionAttributesEqualModNoReturn;

public function name
  input Node n;
  output String name;
algorithm
  name := match n
    local String s;
    case FCore.N(name = s) then s;
  end match;
end name;

public function refName
  input Ref r;
  output String n;
algorithm
  n := name(fromRef(r));
end refName;

public function data
  input Node n;
  output Data d;
algorithm
  d := match n
    case FCore.N(data = d) then d;
  end match;
end data;

public function children
  input Node inNode;
  output Children outChildren;
algorithm
  FCore.N(children = outChildren) := inNode;
end children;

public function setData
  input Node inNode;
  input  Data inData;
  output Node outNode;
protected
  Name n;
  Id i;
  FCore.WeakParents p;
  Children c;
algorithm
  FCore.N(n, i, p, c, _) := inNode;
  outNode := FCore.N(n, i, p, c, inData);
end setData;

public function child
  input Ref inParentRef;
  input Name inName;
  output Ref outChildRef;
algorithm
  outChildRef := childFromNode(fromRef(inParentRef), inName);
end child;

public function childFromNode
  input Node inNode;
  input Name inName;
  output Ref outChildRef;
protected
  Children c;
algorithm
  c := children(inNode);
  outChildRef := RefTree.get(c, inName);
end childFromNode;

public function element2Data
  input SCode.Element inElement;
  input Kind inKind;
  output Data outData;
  output DAE.Var outVar;
algorithm
  (outData, outVar) := match inElement
    local
      String n;
      SCode.Visibility vis;
      SCode.ConnectorType ct;
      Absyn.InnerOuter io;
      SCode.Parallelism prl;
      SCode.Variability var;
      Absyn.Direction dir;
      Data nd;
      DAE.Var i;

    // a component
    case SCode.COMPONENT(n,SCode.PREFIXES(vis,_,_,io,_),
                                    SCode.ATTR(_,ct,prl,var,dir),
                                    _,_,_,_,_)
      algorithm
        nd := FCore.CO(inElement, DAE.NOMOD(), inKind, FCore.VAR_UNTYPED());
        i  := DAE.TYPES_VAR(
                  n,
                  DAE.ATTR(DAEUtil.toConnectorTypeNoState(ct),prl,var,dir,io,vis),
                  DAE.T_UNKNOWN_DEFAULT,
                  DAE.UNBOUND(),false,NONE());
      then
        (nd, i);

  end match;
end element2Data;

public function toPathStr
"returns the path from top to this node"
  input Node inNode;
  output String outStr;
algorithm
  outStr := matchcontinue inNode
    local
     FCore.WeakParents p;
     Ref nr;
     String s;

    // top node
    case FCore.N(_, _, {}, _, _)
      algorithm
        outStr := name(inNode);
      then
        outStr;

    case FCore.N(_, _, p, _, _)
      algorithm
        // The contextual parent is the first one; upgrade just that, rather
        // than the whole list.
        nr := MutableWeak.upgrade(listHead(p));
        true := hasParents(fromRef(nr));
        s := toPathStr(fromRef(nr));
        outStr := s + "." + name(inNode);
      then
        outStr;

    case FCore.N(_, _, p, _, _)
      algorithm
        nr := MutableWeak.upgrade(listHead(p));
        false := hasParents(fromRef(nr));
        outStr := "." + name(inNode);
      then
        outStr;
  end matchcontinue;
end toPathStr;

public function scopeStr
"note that this function returns the scopes in reverse"
  input Scope sc;
  output String s;
algorithm
  s := stringDelimitList(List.map(listReverse(sc), refName), "/");
end scopeStr;

public function isTop
  input Node inNode;
  output Boolean b;
algorithm
  b := match inNode
    case FCore.N(data = FCore.TOP()) then true;
    else false;
  end match;
end isTop;

public function originalScope
"@author:
 return the scope from this ref to the top as a list of references.
 NOTE:
   the starting point reference is included and
   the scope is returned reversed, from leafs
   to top"
  input Ref inRef;
  output Scope outScope;
algorithm
  outScope := originalScope_dispatch(inRef, {});
end originalScope;

public function originalScope_dispatch
"@author:
 return the scope from this ref to the top as a list of references.
 NOTE:
   the starting point reference is included and
   the scope is returned reversed, from leafs
   to top"
  input Ref inRef;
  input Scope inAcc;
  output Scope outScope;
algorithm
  outScope := match inAcc
    local
      Scope acc;
      Ref r;

    // top
    case acc guard isTop(fromRef(inRef))
      then
        listReverse(inRef::acc);

    // not top
    case acc
      algorithm
        r := refOriginalParent(inRef);
      then
        originalScope_dispatch(r, inRef::acc);

  end match;
end originalScope_dispatch;

public function lookupRef
"@author: adrpo
 lookup a reference based on given scope names
 NOTE:
  inRef/outRef could be in a totally different graph"
  input Ref inRef;
  input Scope inScope;
  output Ref outRef;
algorithm
  outRef := match inScope
    local
      Scope s;
      Ref r;

    // for the top, return itself
    case {_} then inRef;

    case s
      algorithm
        // print("Searching for scope: " + toPathStr(fromRef(listHead(s))) + " in " + toPathStr(fromRef(inRef)) + "\n");
        // reverse and remove top
        _::s := listReverse(s);
        r := lookupRef_dispatch(inRef, s);
      then
        r;
  end match;
end lookupRef;

public function lookupRef_dispatch
"@author: adrpo
 lookup a reference based on given scope names
 NOTE:
  inRef/outRef could be in a totally different graph"
  input Ref inRef;
  input Scope inScope;
  output Ref outRef;
algorithm
  outRef := match inScope
    local
      Ref r;
      Scope rest;
      Name n;

    case {} then inRef;

    case r::rest
      algorithm
        n := name(fromRef(r));
        // print("Lookup child: " + n + " in " + toPathStr(fromRef(inRef)) + "\n");
        r := child(inRef, n);
        r := lookupRef_dispatch(r, rest);
      then
        r;

  end match;
end lookupRef_dispatch;

public function isRefTop
  input Ref inRef;
  output Boolean b;
algorithm
  b := isTop(fromRef(inRef));
end isRefTop;

public function apply1
"@author: adrpo
 apply a function on all the subtree pointed by given ref.
 the order of application is dfs."
  input Ref inRef;
  input Apply inApply;
  input ExtraArg inExtraArg;
  output ExtraArg outExtraArg;
  partial function Apply
    input Name name;
    input Ref inRef;
    input ExtraArg inExtraArg;
    output ExtraArg outExtraArg;
  end Apply;
  replaceable type ExtraArg subtypeof Any;
algorithm
  outExtraArg := RefTree.fold(children(fromRef(inRef)), inApply, inExtraArg);
  outExtraArg := inApply(refName(inRef), inRef, outExtraArg);
end apply1;


public function copyRef
"@author: adrpo
 copy a node ref entire subtree
 this is like clone but the parents are kept as they are"
  input Ref inRef;
  input Graph inGraph;
  output Graph outGraph;
  output Ref outRef;
algorithm
  (outGraph, outRef) := match inGraph
    local
      Graph g;
      Ref r;

    case g
      algorithm
        // first copy the entire tree as it is
        // generating new array references
        r := copyRefNoUpdate(inRef);
        // then update all array references
        // in the tree to their new places
        (g, r) := updateRefs(r, g);
      then
        (g, r);

  end match;
end copyRef;

public function updateRefs
"@author: adrpo
 update all parent and node data references in the graph"
  input Ref inRef;
  input Graph inGraph;
  output Graph outGraph;
  output Ref outRef;
algorithm
  (outGraph, outRef) := match inGraph
    local
      Graph g;
      Ref r;

    case g
      algorithm
        // for each node in the tree
        // update all refs from the node parents or node data
        (r, g) := apply1(inRef, updateRefInGraph, (inRef, g));
      then
        (g, r);

  end match;
end updateRefs;

protected function updateRefInGraph
  input Name name;
  input Ref inRef;
  input tuple<Ref, Graph> inTopRefAndGraph;
  output tuple<Ref, Graph> outTopRefAndGraph;
algorithm
  outTopRefAndGraph := match inTopRefAndGraph
    local
      Ref t;
      Graph g;
      Name n;
      Id i;
      FCore.WeakParents p;
      Children c;
      Data d;

    case (t, g)
      algorithm
        // print("Updating references in node: " + toStr(fromRef(inRef)) + " / [" + toPathStr(fromRef(inRef)) + "]\n");
        FCore.N(n, i, p, c, d) := fromRef(inRef);
        p := list(MutableWeak.downgrade(lookupRefFromRef(t, MutableWeak.upgrade(w))) for w in p);
        d := updateRefInData(d, t);
        updateRef(inRef, FCore.N(n, i, p, c, d));
      then
        ((t, g));

  end match;
end updateRefInGraph;

public function lookupRefFromRef
"@author: adrpo
 lookup a reference based on old reference in a different graph"
  input Ref inRef;
  input Ref inOldRef;
  output Ref outRef;
algorithm
  outRef := match inOldRef
    local
      Ref r;
      Scope s;
    case _
      algorithm
        // get the original scope from the old ref
        s := originalScope(inOldRef);
        r := lookupRef(inRef, s);
      then
        r;
  end match;
end lookupRefFromRef;

protected function updateRefInData
"@author: adrpo
 update references in the node data currently just REF and CLONE hold other references.
 if you add more nodes in FCore that have references in them you need to update this function too!"
  input Data inData;
  input Ref inRef;
  output Data outData;
algorithm
  outData := match inData
    local
      Scope sc;

    case FCore.REF(sc)
      algorithm
        sc := List.map1r(sc, lookupRefFromRef, inRef);
      then
        FCore.REF(sc);

    else inData;

  end match;
end updateRefInData;

public function copyRefNoUpdate
"@author: adrpo
 copy a node ref entire subtree"
  input Ref inRef;
  output Ref outRef = copy(fromRef(inRef));
end copyRefNoUpdate;

protected function copy
"@author: adrpo
 copy a node entire subtree.
 this is like clone but the parents are kept as they are"
  input Node inNode;
  output Ref outRef;
protected
  Node node = inNode;
algorithm
  outRef := match node
    case FCore.N()
      algorithm
        // copy children
        node.children := RefTree.map(node.children, copyChild);
      then
        toRef(node);
  end match;
end copy;

protected function copyChild
  input Name name;
  input Ref inRef;
  output Ref ref = copyRefNoUpdate(inRef);
end copyChild;

public function getElement
"@author: adrpo
 get element from the node data"
  input Node inNode;
  output SCode.Element outElement;
algorithm
  outElement := match inNode
    local
      SCode.Element e;
    case FCore.N(data = FCore.CL(e = e)) then e;
    case FCore.N(data = FCore.CO(e = e)) then e;
  end match;
end getElement;

public function getElementFromRef
"@author: adrpo
 get element from the ref"
  input Ref inRef;
  output SCode.Element outElement;
algorithm
  outElement := getElement(fromRef(inRef));
end getElementFromRef;

public function isImplicitRefName
"returns true if the node ref is a for-loop scope or a valueblock scope.
 This is indicated by the name of the frame."
  input Ref r;
  output Boolean b;
algorithm
  b := match r

    case _ guard not isRefTop(r)
      then
        FCore.isImplicitScope(refName(r));

    else false;

  end match;
end isImplicitRefName;

public function refInstance
  input Ref inRef;
  output Ref r;
algorithm
  r := child(inRef, itNodeName);
end refInstance;

public function refRef
  input Ref inRef;
  output Ref r;
algorithm
  r := child(inRef, refNodeName);
end refRef;

annotation(__OpenModelica_Interface="frontend");
end FNode;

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

encapsulated package NFResizableConnections
  "Connection sets of arrays of connectors whose sizes are resizable parameters
   (--resizableArrays). Like NFArrayConnections, but all sizes, loop ranges and
   indices stay symbolic, so that the equations are valid for every value of the
   size parameters (changed with -override without translating again).

   Numbers are piecewise linear expressions in the size parameters in the normal
   form max_i(min_j(a_ij)) with affine a_ij. Comparisons are decided
   symbolically (yes, no or maybe), assuming size parameters >= 1 and the facts
   given by the valid indices of the connections (e.g. N <= P for a[1:N] connected
   to b). Undecidable comparisons give pieces that may be empty: their equations
   are for loops over possibly empty ranges and sums over possibly empty slices.

   The connected connectors are split into pieces (boxes of indices), such that
   every connection maps whole pieces to whole pieces. A union-find over the
   pieces and their dimensions gives the connection sets: per set the free
   dimensions (loops) and the collapsed ones (all elements in the same set).
   Connections inside one array shifted by one (p[i] to p[i+1]) are handled in
   closed form, connections that cover a whole array one to one merge it into
   the other array."

  import FlatModel = NFFlatModel;

protected
  import Binding = NFBinding;
  import Call = NFCall;
  import ComponentRef = NFComponentRef;
  import ConnectEquations = NFConnectEquations;
  import Connector = NFConnector;
  import DAE;
  import Dimension = NFDimension;
  import Equation = NFEquation;
  import ElementSource;
  import MetaModelica.Dangerous.*;
  import Expression = NFExpression;
  import Face = NFConnector.Face;
  import NFFunction.Function;
  import NFInstNode.InstNode;
  import NFInstNode;
  import NFPrefixes.Purity;
  import NFPrefixes.Variability;
  import Operator = NFOperator;
  import Op = NFOperator.Op;
  import SimplifyExp = NFSimplifyExp;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Variable = NFVariable;
  import Class = NFClass;
  import ErrorExt;
  import AbsynUtil;
  import UnorderedMap;
  import UnorderedSet;

  constant Integer NO = 0;
  constant Integer YES = 1;
  constant Integer MAYBE = 2;
  constant Integer PARAM_MIN = 1 "size parameters are at least this";
  constant Integer MIN_SIZE = 2 "resizable dimensions and connect loops have at least this many elements";
  constant Integer MAX_ROUNDS = 50;

  // ---------------------------------------------------------------------------
  // affine expressions c + sum k_p * p
  // ---------------------------------------------------------------------------

  uniontype Aff
    record AFF
      Integer c;
      list<tuple<String, Integer>> k "sorted by name, no zero coefficients";
    end AFF;
  end Aff;

  function affInt
    input Integer c;
    output Aff a = AFF(c, {});
  end affInt;

  function affParam
    input String name;
    output Aff a = AFF(0, {(name, 1)});
  end affParam;

  function affAdd
    input Aff a;
    input Aff b;
    output Aff res;
  protected
    list<tuple<String, Integer>> k1, k2, k = {};
    String n1, n2;
    Integer c1, c2, ca, cb;
  algorithm
    AFF(ca, k1) := a;
    AFF(cb, k2) := b;
    while not listEmpty(k1) and not listEmpty(k2) loop
      (n1, c1) := listHead(k1);
      (n2, c2) := listHead(k2);
      if n1 == n2 then
        if c1 + c2 <> 0 then
          k := (n1, c1 + c2) :: k;
        end if;
        k1 := listRest(k1);
        k2 := listRest(k2);
      elseif stringCompare(n1, n2) < 0 then
        k := (n1, c1) :: k;
        k1 := listRest(k1);
      else
        k := (n2, c2) :: k;
        k2 := listRest(k2);
      end if;
    end while;
    res := AFF(ca + cb, List.append_reverse(k, listAppend(k1, k2)));
  end affAdd;

  function affScale
    input Aff a;
    input Integer f;
    output Aff res;
  protected
    Integer c;
    list<tuple<String, Integer>> k;
  algorithm
    AFF(c, k) := a;
    if f == 0 then
      res := AFF(0, {});
    else
      res := AFF(c * f, list((Util.tuple21(t), f * Util.tuple22(t)) for t in k));
    end if;
  end affScale;

  function affNeg
    input Aff a;
    output Aff res = affScale(a, -1);
  end affNeg;

  function affSub
    input Aff a;
    input Aff b;
    output Aff res = affAdd(a, affNeg(b));
  end affSub;

  function affIsConst
    input Aff a;
    output Boolean b;
  protected
    list<tuple<String, Integer>> k;
  algorithm
    AFF(k = k) := a;
    b := listEmpty(k);
  end affIsConst;

  function affString
    input Aff a;
    output String str;
  protected
    Integer c, v;
    list<tuple<String, Integer>> k;
    list<String> strl = {};
    String n;
  algorithm
    AFF(c, k) := a;
    for t in k loop
      (n, v) := t;
      strl := (if v == 1 then n elseif v == -1 then "-" + n else intString(v) + "*" + n) :: strl;
    end for;
    if c <> 0 or listEmpty(strl) then
      strl := intString(c) :: strl;
    end if;
    str := stringDelimitList(listReverseInPlace(strl), " + ");
  end affString;

  function affNonNeg
    "a >= 0 for all parameter values >= PARAM_MIN"
    input Aff a;
    output Boolean b = true;
  protected
    Integer c, s, v;
    list<tuple<String, Integer>> k;
  algorithm
    AFF(c, k) := a;
    s := c;
    for t in k loop
      (_, v) := t;
      if v < 0 then
        b := false;
        return;
      end if;
      s := s + v * PARAM_MIN;
    end for;
    b := s >= 0;
  end affNonNeg;

  function affProvable
    "a >= 0 from the parameter bounds and up to two facts"
    input Aff a;
    input list<Aff> facts;
    output Boolean b = true;
  protected
    list<Aff> rest = facts;
    Aff f, d;
  algorithm
    if affNonNeg(a) then
      return;
    end if;
    // a fact without a common parameter can not help: a - f >= 0 then implies a >= 0
    while not listEmpty(rest) loop
      f :: rest := rest;
      if affSharesParam(a, f) then
        d := affSub(a, f);
        if affNonNeg(d) then
          return;
        end if;
        for h in rest loop
          if affSharesParam(d, h) and affNonNeg(affSub(d, h)) then
            return;
          end if;
        end for;
      end if;
    end while;
    b := false;
  end affProvable;

  function affSharesParam
    input Aff a1;
    input Aff a2;
    output Boolean b = false;
  protected
    list<tuple<String, Integer>> k1, k2;
    String n1, n2;
    Integer c;
  algorithm
    AFF(k = k1) := a1;
    AFF(k = k2) := a2;
    // both sorted by name
    while not (listEmpty(k1) or listEmpty(k2)) loop
      (n1, _) := listHead(k1);
      (n2, _) := listHead(k2);
      c := stringCompare(n1, n2);
      if c == 0 then
        b := true;
        return;
      elseif c < 0 then
        k1 := listRest(k1);
      else
        k2 := listRest(k2);
      end if;
    end while;
  end affSharesParam;

  function affLe
    "a <= b: YES, NO or MAYBE"
    input Aff a;
    input Aff b;
    input list<Aff> facts;
    output Integer res;
  protected
    Aff d = affSub(b, a);
    Integer c;
  algorithm
    if affIsConst(d) then
      AFF(c = c) := d;
      res := if c >= 0 then YES else NO;
    elseif affProvable(d, facts) then
      res := YES;
    elseif affProvable(affAdd(affNeg(d), affInt(-1)), facts) then
      res := NO;
    else
      res := MAYBE;
    end if;
  end affLe;

  // ---------------------------------------------------------------------------
  // symbolic numbers max_i(min_j(a_ij))
  // ---------------------------------------------------------------------------

  type Term = list<Aff> "min over the elements";

  uniontype Sym
    record SYM
      list<list<Aff>> terms "max over the terms, a term is the min over its elements";
      String key "unique string of the normal form";
    end SYM;
  end Sym;

  function symInt
    input Integer c;
    output Sym s = SYM({{affInt(c)}}, intString(c));
  end symInt;

  function symAff
    input Aff a;
    output Sym s = SYM({{a}}, affString(a));
  end symAff;

  function symString
    input Sym s;
    output String str;
  algorithm
    SYM(key = str) := s;
  end symString;

  function symEq
    input Sym a;
    input Sym b;
    output Boolean eq = symString(a) == symString(b);
  end symEq;

  function symIsAff
    input Sym s;
    output Boolean b;
  algorithm
    b := match s
      case SYM(terms = {{_}}) then true;
      else false;
    end match;
  end symIsAff;

  function symGetAff
    input Sym s;
    output Aff a;
  algorithm
    SYM(terms = {{a}}) := s;
  end symGetAff;

  function termString
    input list<Aff> t;
    output String str;
  algorithm
    str := match t
      case {_} then affString(listHead(t));
      else "min(" + stringDelimitList(list(affString(a) for a in t), ", ") + ")";
    end match;
  end termString;

  function termLe
    "min(t) <= min(u) for certain: every element of u is >= some element of t"
    input list<Aff> t;
    input list<Aff> u;
    input list<Aff> facts;
    output Boolean res = true;
  protected
    Boolean found;
  algorithm
    for b in u loop
      found := false;
      for a in t loop
        if affLe(a, b, facts) == YES then
          found := true;
          break;
        end if;
      end for;
      if not found then
        res := false;
        return;
      end if;
    end for;
  end termLe;

  function termGt
    "min(t) > min(u) for certain: some element of u is < every element of t"
    input list<Aff> t;
    input list<Aff> u;
    input list<Aff> facts;
    output Boolean res = false;
  protected
    Boolean all_gt;
  algorithm
    for b in u loop
      all_gt := true;
      for a in t loop
        if affLe(a, b, facts) <> NO then
          all_gt := false;
          break;
        end if;
      end for;
      if all_gt then
        res := true;
        return;
      end if;
    end for;
  end termGt;

  function pruneTerm
    "min over affine expressions without the elements >= another one, sorted"
    input list<Aff> t;
    input list<Aff> facts;
    output list<Aff> res = {};
  protected
    Boolean dominated;
  algorithm
    for a in t loop
      dominated := false;
      for b in res loop
        if affLe(b, a, facts) == YES then
          dominated := true;
          break;
        end if;
      end for;
      if not dominated then
        res := a :: list(b for b guard affLe(a, b, facts) <> YES in res);
      end if;
    end for;
    res := List.sort(res, affGreater);
  end pruneTerm;

  function affGreater
    input Aff a;
    input Aff b;
    output Boolean gt = stringCompare(affString(a), affString(b)) > 0;
  end affGreater;

  function symMake
    "the normal form of max over terms"
    input list<list<Aff>> terms;
    input list<Aff> facts;
    output Sym s;
  protected
    list<list<Aff>> keep = {};
    Boolean dominated;
    list<String> strl;
    UnorderedMap<String, Term> uniq;
  algorithm
    for t in terms loop
      t := pruneTerm(t, facts);
      dominated := false;
      for u in keep loop
        if termLe(t, u, facts) then
          dominated := true;
          break;
        end if;
      end for;
      if not dominated then
        keep := t :: list(u for u guard not termLe(u, t, facts) in keep);
      end if;
    end for;
    // unique terms, sorted by their strings (the normal form)
    uniq := UnorderedMap.new<Term>(stringHashDjb2, stringEq);
    for t in keep loop
      UnorderedMap.tryAdd(termString(t), t, uniq);
    end for;
    strl := List.sort(UnorderedMap.keyList(uniq), stringGreater);
    keep := list(UnorderedMap.getOrFail(str, uniq) for str in strl);
    s := SYM(keep, if listLength(strl) == 1 then listHead(strl) else "max(" + stringDelimitList(strl, ", ") + ")");
  end symMake;

  function stringGreater
    input String a;
    input String b;
    output Boolean gt = stringCompare(a, b) > 0;
  end stringGreater;

  function symAdd
    input Sym a;
    input Sym b;
    input list<Aff> facts;
    output Sym s;
  protected
    list<list<Aff>> ta, tb, terms = {};
    list<Aff> t;
  algorithm
    SYM(terms = ta) := a;
    SYM(terms = tb) := b;
    if symIsAff(a) and symIsAff(b) then
      s := symAff(affAdd(symGetAff(a), symGetAff(b)));
      return;
    end if;
    for x in ta loop
      for y in tb loop
        t := {};
        for ex in x loop
          for ey in y loop
            t := affAdd(ex, ey) :: t;
          end for;
        end for;
        terms := t :: terms;
      end for;
    end for;
    s := symMake(terms, facts);
  end symAdd;

  function symAddInt
    input Sym a;
    input Integer c;
    input list<Aff> facts;
    output Sym s = symAdd(a, symInt(c), facts);
  end symAddInt;

  function symMin
    input Sym a;
    input Sym b;
    input list<Aff> facts;
    output Sym s;
  protected
    list<list<Aff>> ta, tb, terms = {};
  algorithm
    if symEq(a, b) then
      s := a;
      return;
    end if;
    SYM(terms = ta) := a;
    SYM(terms = tb) := b;
    for x in ta loop
      for y in tb loop
        terms := listAppend(x, y) :: terms;
      end for;
    end for;
    s := symMake(terms, facts);
  end symMin;

  function symMax
    input Sym a;
    input Sym b;
    input list<Aff> facts;
    output Sym s;
  protected
    list<list<Aff>> ta, tb;
  algorithm
    if symEq(a, b) then
      s := a;
      return;
    end if;
    SYM(terms = ta) := a;
    SYM(terms = tb) := b;
    s := symMake(listAppend(ta, tb), facts);
  end symMax;

  function symNeg
    "-max_i min_j a_ij = min_i max_j (-a_ij)"
    input Sym a;
    input list<Aff> facts;
    output Sym s;
  protected
    list<list<Aff>> ta;
    Boolean first = true;
    Sym m;
  algorithm
    if symIsAff(a) then
      s := symAff(affNeg(symGetAff(a)));
      return;
    end if;
    SYM(terms = ta) := a;
    for t in ta loop
      m := symMake(list({affNeg(x)} for x in t), facts);
      s := if first then m else symMin(s, m, facts);
      first := false;
    end for;
  end symNeg;

  function symSub
    input Sym a;
    input Sym b;
    input list<Aff> facts;
    output Sym s = symAdd(a, symNeg(b, facts), facts);
  end symSub;

  function symLe
    "a <= b: YES, NO or MAYBE"
    input Sym a;
    input Sym b;
    input list<Aff> facts;
    output Integer res;
  protected
    Sym d;
    list<list<Aff>> td, ta, tb;
    Aff zero = affInt(0);
    Boolean b1, b2;
  algorithm
    if symEq(a, b) then
      res := YES;
      return;
    end if;
    if symIsAff(a) and symIsAff(b) then
      res := affLe(symGetAff(a), symGetAff(b), facts);
      return;
    end if;
    // the sign of the difference b - a = max_i min_j d_ij
    d := symSub(b, a, facts);
    SYM(terms = td) := d;
    for t in td loop
      if List.all(list(affLe(zero, x, facts) == YES for x in t), Util.id) then
        res := YES;
        return;
      end if;
    end for;
    b1 := true;
    for t in td loop
      if not List.any(list(affLe(zero, x, facts) == NO for x in t), Util.id) then
        b1 := false;
        break;
      end if;
    end for;
    if b1 then
      res := NO;
      return;
    end if;
    // term by term
    SYM(terms = ta) := a;
    SYM(terms = tb) := b;
    b1 := true;
    for t in ta loop
      b2 := false;
      for u in tb loop
        if termLe(t, u, facts) then
          b2 := true;
          break;
        end if;
      end for;
      if not b2 then
        b1 := false;
        break;
      end if;
    end for;
    if b1 then
      res := YES;
      return;
    end if;
    for t in ta loop
      b2 := true;
      for u in tb loop
        if not termGt(t, u, facts) then
          b2 := false;
          break;
        end if;
      end for;
      if b2 then
        res := NO;
        return;
      end if;
    end for;
    res := MAYBE;
  end symLe;

  function symToExp
    input Sym s;
    input UnorderedMap<String, Expression> params;
    output Expression exp;
  protected
    list<list<Aff>> terms;
    list<Expression> maxl, minl;
  algorithm
    SYM(terms = terms) := s;
    maxl := {};
    for t in terms loop
      minl := list(affToExp(a, params) for a in t);
      maxl := foldBuiltin(NFBuiltinFuncs.MIN_INT, minl) :: maxl;
    end for;
    exp := foldBuiltin(NFBuiltinFuncs.MAX_INT, listReverseInPlace(maxl));
  end symToExp;

  function foldBuiltin
    input Function fn;
    input list<Expression> expl;
    output Expression exp;
  protected
    list<Expression> rest;
  algorithm
    exp :: rest := expl;
    for e in rest loop
      exp := Expression.CALL(Call.makeTypedCall(fn, {exp, e},
        NFPrefixes.variabilityMax(Expression.variability(exp), Expression.variability(e)), Purity.PURE));
    end for;
  end foldBuiltin;

  function affToExp
    input Aff a;
    input UnorderedMap<String, Expression> params;
    output Expression exp;
  protected
    Integer c, v;
    list<tuple<String, Integer>> k;
    String n;
    Expression e;
  algorithm
    AFF(c, k) := a;
    exp := Expression.INTEGER(c);
    for t in k loop
      (n, v) := t;
      e := UnorderedMap.getOrFail(n, params);
      if v <> 1 then
        e := Expression.BINARY(Expression.INTEGER(v), Operator.makeMul(Type.INTEGER()), e);
      end if;
      exp := Expression.BINARY(exp, Operator.makeAdd(Type.INTEGER()), e);
    end for;
    exp := SimplifyExp.simplify(exp);
  end affToExp;

  // ---------------------------------------------------------------------------
  // intervals [lo, hi] (step 1, empty if hi < lo) and boxes of intervals
  // ---------------------------------------------------------------------------

  uniontype Iv
    record IV
      Sym lo;
      Sym hi;
    end IV;
  end Iv;

  type Box = list<Iv>;

  function ivLo
    input Iv iv;
    output Sym lo;
  algorithm
    IV(lo = lo) := iv;
  end ivLo;

  function ivHi
    input Iv iv;
    output Sym hi;
  algorithm
    IV(hi = hi) := iv;
  end ivHi;

  function ivString
    input Iv iv;
    output String str;
  protected
    Sym lo, hi;
  algorithm
    IV(lo, hi) := iv;
    str := symString(lo) + ":" + symString(hi);
  end ivString;

  function boxString
    input Box box;
    output String str = "[" + stringDelimitList(list(ivString(iv) for iv in box), ", ") + "]";
  end boxString;

  function ivEmpty
    input Iv iv;
    input list<Aff> facts;
    output Integer res;
  protected
    Sym lo, hi;
  algorithm
    IV(lo, hi) := iv;
    res := match symLe(lo, hi, facts)
      case 1 then NO;   // YES
      case 0 then YES;  // NO
      else MAYBE;
    end match;
  end ivEmpty;

  function boxEmpty
    input Box box;
    input list<Aff> facts;
    output Integer res = NO;
  protected
    Integer r;
  algorithm
    for iv in box loop
      r := ivEmpty(iv, facts);
      if r == YES then
        res := YES;
        return;
      elseif r == MAYBE then
        res := MAYBE;
      end if;
    end for;
  end boxEmpty;

  function ivInter
    input Iv a;
    input Iv b;
    input list<Aff> facts;
    output Iv res;
  algorithm
    res := IV(symMax(a.lo, b.lo, facts), symMin(a.hi, b.hi, facts));
  end ivInter;

  function ivMinus
    "a without b: up to two pieces, possibly empty"
    input Iv a;
    input Iv b;
    input list<Aff> facts;
    output list<Iv> res = {};
  protected
    Iv left, right;
  algorithm
    left := IV(a.lo, symMin(a.hi, symAddInt(b.lo, -1, facts), facts));
    right := IV(symMax(a.lo, symAddInt(b.hi, 1, facts), facts), a.hi);
    if ivEmpty(right, facts) <> YES then
      res := right :: res;
    end if;
    if ivEmpty(left, facts) <> YES then
      res := left :: res;
    end if;
  end ivMinus;

  function boxInter
    input Box a;
    input Box b;
    input list<Aff> facts;
    output Box res = List.threadMap(a, b, function ivInter(facts = facts));
  end boxInter;

  function boxMinus
    "a without b as disjoint boxes"
    input Box a;
    input Box b;
    input list<Aff> facts;
    output list<Box> res = {};
  protected
    array<Iv> rest = listArray(a);
    array<Iv> bb = listArray(b);
    Box bx;
  algorithm
    for d in 1:arrayLength(rest) loop
      for p in ivMinus(rest[d], bb[d], facts) loop
        bx := {};
        for j in arrayLength(rest):-1:1 loop
          bx := (if j == d then p else rest[j]) :: bx;
        end for;
        if boxEmpty(bx, facts) <> YES then
          res := bx :: res;
        end if;
      end for;
      rest[d] := ivInter(rest[d], bb[d], facts);
    end for;
    res := listReverseInPlace(res);
  end boxMinus;

  function boxContains
    "b is a subset of a for certain"
    input Box a;
    input Box b;
    input list<Aff> facts;
    output Boolean res = true;
  protected
    list<Iv> rb = b;
    Iv y;
  algorithm
    for x in a loop
      y :: rb := rb;
      if symLe(x.lo, y.lo, facts) <> YES or symLe(y.hi, x.hi, facts) <> YES then
        res := false;
        return;
      end if;
    end for;
  end boxContains;

  function boxKey
    input Box box;
    output String key = boxString(box);
  end boxKey;

  // ---------------------------------------------------------------------------
  // graph: connector arrays and connections (edges) between them
  // ---------------------------------------------------------------------------

  uniontype Side
    "one side of a connection: per dimension of the connector the iterator of
     the connection domain (0 for a constant index) and an offset:
     index = iterator + offset, or index = offset"
    record SIDE
      Integer vertex;
      list<Integer> iters;
      list<Sym> offs;
    end SIDE;
  end Side;

  function sideVertex
    input Side side;
    output Integer v;
  algorithm
    SIDE(vertex = v) := side;
  end sideVertex;

  uniontype Edge
    record EDGE
      Box dom "the ranges of the iterators";
      Side a;
      Side b;
      DAE.ElementSource source;
    end EDGE;
  end Edge;

  uniontype Vertex
    record VERTEX
      String name;
      Option<Connector> conn "NONE for virtual hubs";
      Box box;
    end VERTEX;
  end Vertex;

  function vertexBox
    input Vector<Vertex> vertices;
    input Integer v;
    output Box box;
  algorithm
    VERTEX(box = box) := Vector.get(vertices, v);
  end vertexBox;

  function vertexName
    input Vector<Vertex> vertices;
    input Integer v;
    output String name;
  algorithm
    VERTEX(name = name) := Vector.get(vertices, v);
  end vertexName;

  function sideImage
    input Side side;
    input Box dom;
    input list<Aff> facts;
    output Box box = {};
  protected
    list<Sym> offs = side.offs;
    Sym off;
    Iv iv;
  algorithm
    for it in side.iters loop
      off :: offs := offs;
      if it > 0 then
        iv := listGet(dom, it);
        box := IV(symAdd(iv.lo, off, facts), symAdd(iv.hi, off, facts)) :: box;
      else
        box := IV(off, off) :: box;
      end if;
    end for;
    box := listReverseInPlace(box);
  end sideImage;

  function sidePreimage
    "the part of the domain mapped into box"
    input Side side;
    input Box dom;
    input Box box;
    input list<Aff> facts;
    output Box res;
  protected
    array<Iv> ivs = listArray(dom);
    list<Sym> offs = side.offs;
    list<Iv> bl = box;
    Sym off;
    Iv b;
  algorithm
    for it in side.iters loop
      off :: offs := offs;
      b :: bl := bl;
      if it > 0 then
        ivs[it] := ivInter(ivs[it], IV(symSub(b.lo, off, facts), symSub(b.hi, off, facts)), facts);
      end if;
    end for;
    res := arrayList(ivs);
  end sidePreimage;

  function sideConstIn
    "every constant index of the side lies in box for certain"
    input Side side;
    input Box box;
    input list<Aff> facts;
    output Boolean res = true;
  protected
    list<Sym> offs = side.offs;
    list<Iv> bl = box;
    Sym off;
    Iv b;
  algorithm
    for it in side.iters loop
      off :: offs := offs;
      b :: bl := bl;
      if it == 0 and (symLe(b.lo, off, facts) <> YES or symLe(off, b.hi, facts) <> YES) then
        res := false;
        return;
      end if;
    end for;
  end sideConstIn;

  function addFact
    input Sym f;
    input UnorderedSet<String> keys;
    input output list<Aff> facts;
  algorithm
    if symIsAff(f) and not affIsConst(symGetAff(f)) and not UnorderedSet.contains(symString(f), keys) then
      UnorderedSet.add(symString(f), keys);
      facts := symGetAff(f) :: facts;
    end if;
  end addFact;

  function indexFacts
    "resizable connector arrays and connect loops have at least MIN_SIZE elements
     (as the backend requires). Valid indices: the image of a certainly non-empty
     connection domain lies in the connector array, which gives facts like N <= P"
    input Vector<Vertex> vertices;
    input list<Edge> edges;
    output list<Aff> facts = {};
  protected
    list<Iv> vbox;
    Iv viv;
    list<Aff> size_facts;
    UnorderedSet<String> keys = UnorderedSet.new(stringHashDjb2, stringEq);
  algorithm
    for v in 1:Vector.size(vertices) loop
      for iv in vertexBox(vertices, v) loop
        facts := addFact(symSub(iv.hi, symAddInt(iv.lo, MIN_SIZE - 1, {}), {}), keys, facts);
      end for;
    end for;
    for e in edges loop
      for iv in e.dom loop
        facts := addFact(symSub(iv.hi, symAddInt(iv.lo, MIN_SIZE - 1, {}), {}), keys, facts);
      end for;
    end for;
    size_facts := facts;

    for e in edges loop
      if boxEmpty(e.dom, size_facts) == NO then
        for side in {e.a, e.b} loop
          vbox := vertexBox(vertices, side.vertex);
          for iv in sideImage(side, e.dom, {}) loop
            viv :: vbox := vbox;
            facts := addFact(symSub(viv.hi, iv.hi, {}), keys, facts);
            facts := addFact(symSub(iv.lo, viv.lo, {}), keys, facts);
          end for;
        end for;
      end if;
    end for;
  end indexFacts;

  // ---------------------------------------------------------------------------
  // contraction of one to one connected arrays, shifts inside one array
  // ---------------------------------------------------------------------------

  uniontype Merge
    "x merged into y: y[d'] = x[d] + c for (d, c) = tr[d']"
    record MERGE
      Integer x;
      Integer y;
      list<tuple<Integer, Sym>> tr;
    end MERGE;
  end Merge;

  function substituteSide
    input Side side;
    input Integer x;
    input Integer y;
    input list<tuple<Integer, Sym>> tr;
    input list<Aff> facts;
    output Side res;
  protected
    array<Integer> iters;
    array<Sym> offs;
    list<Integer> it_l = {};
    list<Sym> off_l = {};
    Integer d;
    Sym c;
  algorithm
    if side.vertex <> x then
      res := side;
      return;
    end if;
    iters := listArray(side.iters);
    offs := listArray(side.offs);
    for t in tr loop
      (d, c) := t;
      it_l := iters[d] :: it_l;
      off_l := symAdd(offs[d], c, facts) :: off_l;
    end for;
    res := SIDE(y, listReverseInPlace(it_l), listReverseInPlace(off_l));
  end substituteSide;

  function fullBijection
    "the transformation x -> y if the edge maps all of sx.vertex one to one into
     sy.vertex (every dimension its own iterator)"
    input Vector<Vertex> vertices;
    input Edge e;
    input Side sx;
    input Side sy;
    input list<Aff> facts;
    output Option<list<tuple<Integer, Sym>>> otr = NONE();
  protected
    list<Integer> its_x = sx.iters, its_y = sy.iters;
    array<Sym> offx = listArray(sx.offs);
    list<Sym> offy = sy.offs;
    list<Iv> img, vbox;
    list<tuple<Integer, Sym>> tr = {};
    Integer d;
    Sym oy;
    UnorderedMap<Integer, Integer> pos_x "iterator -> dimension of x";
    UnorderedSet<Integer> set_y;
  algorithm
    // every dimension of both sides its own iterator, all iterators of the domain
    pos_x := UnorderedMap.new<Integer>(Util.id, intEq);
    d := 0;
    for it in its_x loop
      d := d + 1;
      UnorderedMap.add(it, d, pos_x);
    end for;
    set_y := UnorderedSet.fromList(its_y, Util.id, intEq);
    if sx.vertex == sy.vertex or UnorderedMap.contains(0, pos_x) or UnorderedSet.contains(0, set_y) or
       UnorderedMap.size(pos_x) <> listLength(its_x) or UnorderedSet.size(set_y) <> listLength(its_y) or
       listLength(its_x) <> listLength(e.dom) or listLength(its_y) <> listLength(e.dom) then
      return;
    end if;
    img := sideImage(sx, e.dom, facts);
    vbox := vertexBox(vertices, sx.vertex);
    for iv in img loop
      if not (symEq(iv.lo, ivLo(listHead(vbox))) and symEq(iv.hi, ivHi(listHead(vbox)))) then
        return;
      end if;
      vbox := listRest(vbox);
    end for;
    for it in its_y loop
      oy :: offy := offy;
      d := UnorderedMap.getOrFail(it, pos_x);
      tr := (d, symSub(oy, offx[d], facts)) :: tr;
    end for;
    otr := SOME(listReverseInPlace(tr));
  end fullBijection;

  function contract
    "merges arrays that are fully and one to one connected to another array"
    input Vector<Vertex> vertices;
    input array<Boolean> alive;
    input output list<Edge> edges;
    input list<Aff> facts;
    output list<Merge> merges = {};
  protected
    Boolean changed = true;
    Integer k, x, y, z, w;
    Option<list<tuple<Integer, Sym>>> otr;
    list<tuple<Integer, Sym>> tr, tz;
    array<Edge> ea;
    Edge ek, ej;
  algorithm
    while changed loop
      changed := false;
      ea := listArray(edges);
      for k in 1:arrayLength(ea) loop
        ek := ea[k];
        for sides in {(ek.a, ek.b), (ek.b, ek.a)} loop
          otr := fullBijection(vertices, ek, Util.tuple21(sides), Util.tuple22(sides), facts);
          if isSome(otr) then
            SOME(tr) := otr;
            x := sideVertex(Util.tuple21(sides));
            y := sideVertex(Util.tuple22(sides));
            edges := {};
            for j in arrayLength(ea):-1:1 loop
              if j <> k then
                ej := ea[j];
                edges := EDGE(ej.dom, substituteSide(ej.a, x, y, tr, facts),
                              substituteSide(ej.b, x, y, tr, facts), ej.source) :: edges;
              end if;
            end for;
            arrayUpdate(alive, x, false);
            // z -> x -> y
            merges := list(composeMerge(m, x, y, tr, facts) for m in merges);
            merges := MERGE(x, y, tr) :: merges;
            changed := true;
            break;
          end if;
        end for;
        if changed then
          break;
        end if;
      end for;
    end while;
  end contract;

  function composeMerge
    input Merge m;
    input Integer x;
    input Integer y;
    input list<tuple<Integer, Sym>> tr;
    input list<Aff> facts;
    output Merge res;
  protected
    array<tuple<Integer, Sym>> tz;
    Integer d;
    Sym c;
    list<tuple<Integer, Sym>> l = {};
  algorithm
    if m.y <> x then
      res := m;
      return;
    end if;
    // y[d'] = x[d2] + c = z[tz[d2].d] + tz[d2].c + c
    tz := listArray(m.tr);
    for t in tr loop
      (d, c) := t;
      l := (Util.tuple21(tz[d]), symAdd(c, Util.tuple22(tz[d]), facts)) :: l;
    end for;
    res := MERGE(m.x, y, listReverseInPlace(l));
  end composeMerge;

  function mergedImage
    "the image of the box of x in y"
    input Box box;
    input list<tuple<Integer, Sym>> tr;
    input list<Aff> facts;
    output Box res;
  protected
    array<Iv> b = listArray(box);
    Integer d;
    Sym c;
  algorithm
    res := list(IV(symAdd(ivLo(b[Util.tuple21(t)]), Util.tuple22(t), facts),
                   symAdd(ivHi(b[Util.tuple21(t)]), Util.tuple22(t), facts)) for t in tr);
  end mergedImage;

  function reduceSelfShifts
    "connect(p[.., i, ..], p[.., i + s, ..]) for i in lo:hi with s = +-1 joins
     p[.., min(lo, lo+s):max(hi, hi+s), ..] into one set, for every size and also
     for an empty domain. Such an edge is replaced by a virtual hub vertex
     connected to the whole range."
    input Vector<Vertex> vertices;
    input array<Boolean> alive;
    input output list<Edge> edges;
    input list<Aff> facts;
    output array<Boolean> outAlive;
  protected
    list<Edge> res = {};
    list<Integer> diff;
    array<Integer> ia, ib;
    array<Sym> oa, ob;
    Integer d, it, n, hub, newit;
    Sym shift, lo, hi;
    array<Iv> dom;
    Box hub_box, new_dom;
    list<Integer> hub_iters, p_iters;
    list<Sym> hub_offs, p_offs;
    list<Boolean> alive_l;
  algorithm
    alive_l := listReverse(arrayList(alive));
    for e in edges loop
      if e.a.vertex <> e.b.vertex then
        res := e :: res;
        continue;
      end if;
      ia := listArray(e.a.iters); ib := listArray(e.b.iters);
      oa := listArray(e.a.offs); ob := listArray(e.b.offs);
      diff := list(j for j guard not (ia[j] == ib[j] and symEq(oa[j], ob[j])) in 1:arrayLength(ia));
      if listEmpty(diff) then
        continue; // p[i] -- p[i]
      end if;
      if listLength(diff) > 1 then
        unsupported("a connection inside one array shifted in more than one dimension", e.source);
      end if;
      d := listHead(diff);
      if ia[d] == 0 or ia[d] <> ib[d] then
        unsupported("a connection inside one array with a constant or permuted index", e.source);
      end if;
      shift := symSub(ob[d], oa[d], facts);
      if not (symEq(shift, symInt(1)) or symEq(shift, symInt(-1))) then
        unsupported("a connection inside one array shifted by " + symString(shift), e.source);
      end if;
      it := ia[d];
      dom := listArray(e.dom);
      n := arrayLength(dom);
      lo := symMin(symAdd(ivLo(dom[it]), oa[d], facts), symAdd(ivLo(dom[it]), ob[d], facts), facts);
      hi := symMax(symAdd(ivHi(dom[it]), oa[d], facts), symAdd(ivHi(dom[it]), ob[d], facts), facts);
      // the hub: [1:1] and the other iterators of the domain
      hub_box := IV(symInt(1), symInt(1)) :: list(dom[j] for j guard j <> it in 1:n);
      hub := Vector.size(vertices) + 1;
      Vector.push(vertices, VERTEX("$hub" + intString(hub), NONE(), hub_box));
      alive_l := true :: alive_l;
      // new domain: the shifted iterator replaced by [1:1], the whole range as a new last iterator
      newit := n + 1;
      new_dom := listAppend(list(if j == it then IV(symInt(1), symInt(1)) else dom[j] for j in 1:n), {IV(lo, hi)});
      hub_iters := 0 :: list(j for j guard j <> it in 1:n);
      hub_offs := symInt(1) :: list(symInt(0) for j guard j <> it in 1:n);
      p_iters := list(if j == d then newit else ia[j] for j in 1:arrayLength(ia));
      p_offs := list(if j == d then symInt(0) else oa[j] for j in 1:arrayLength(ia));
      res := EDGE(new_dom, SIDE(hub, hub_iters, hub_offs), SIDE(e.a.vertex, p_iters, p_offs), e.source) :: res;
    end for;
    edges := listReverseInPlace(res);
    outAlive := listArray(listReverseInPlace(alive_l));
  end reduceSelfShifts;

  function unsupported
    input String msg;
    input DAE.ElementSource source;
  algorithm
    Error.addSourceMessage(Error.INTERNAL_ERROR,
      {"--resizableArrays: " + msg + " is not supported in connections yet."}, ElementSource.getInfo(source));
    fail();
  end unsupported;

  // ---------------------------------------------------------------------------
  // pieces
  // ---------------------------------------------------------------------------

  function splitPieces
    "splits every piece by box into the part inside and the parts outside"
    input list<Box> pieces;
    input Box box;
    input list<Aff> facts;
    output list<Box> res = {};
    output Boolean changed = false;
  protected
    Box inside;
    list<Box> uniq;
    UnorderedSet<String> keys = UnorderedSet.new(stringHashDjb2, stringEq);
    String key;
  algorithm
    for p in pieces loop
      inside := boxInter(p, box, facts);
      if boxEmpty(inside, facts) == YES or boxContains(box, p, facts) then
        res := p :: res;
      else
        changed := true;
        res := inside :: res;
        res := List.append_reverse(boxMinus(p, box, facts), res);
      end if;
    end for;
    // unique pieces
    uniq := {};
    for p in res loop
      key := boxKey(p);
      if not UnorderedSet.contains(key, keys) then
        UnorderedSet.add(key, keys);
        uniq := p :: uniq;
      end if;
    end for;
    res := uniq;
    if listLength(res) > Flags.getConfigInt(Flags.RESIZABLE_MAX_PIECES) then
      Error.addInternalError(getInstanceName() + ": --resizableArrays: a connector array is split into more than " + intString(Flags.getConfigInt(Flags.RESIZABLE_MAX_PIECES))
        + " pieces (connections of many single elements, or shifted connections around a cycle).", sourceInfo());
      fail();
    end if;
  end splitPieces;

  function computePieces
    input Vector<Vertex> vertices;
    input array<Boolean> alive;
    input list<Edge> edges;
    input list<tuple<Integer, Box>> splits;
    input list<Aff> facts;
    output array<list<Box>> pieces;
  protected
    Boolean changed, c;
    Integer v;
    Box b, pre;
    list<Box> pl;
    Side sa, sb;
  algorithm
    pieces := arrayCreate(Vector.size(vertices), {});
    for v in 1:Vector.size(vertices) loop
      if alive[v] then
        pieces[v] := {vertexBox(vertices, v)};
      end if;
    end for;
    for s in splits loop
      (v, b) := s;
      (pl, _) := splitPieces(pieces[v], b, facts);
      pieces[v] := pl;
    end for;
    for round in 1:MAX_ROUNDS loop
      changed := false;
      for e in edges loop
        for sides in {(e.a, e.b), (e.b, e.a)} loop
          (sa, sb) := sides;
          (pl, c) := splitPieces(pieces[sa.vertex], sideImage(sa, e.dom, facts), facts);
          pieces[sa.vertex] := pl;
          changed := changed or c;
          for q in pieces[sb.vertex] loop
            if sideConstIn(sb, q, facts) then
              pre := sidePreimage(sb, e.dom, q, facts);
              if boxEmpty(pre, facts) <> YES then
                (pl, c) := splitPieces(pieces[sa.vertex], sideImage(sa, pre, facts), facts);
                pieces[sa.vertex] := pl;
                changed := changed or c;
              end if;
            end if;
          end for;
        end for;
      end for;
      if not changed then
        return;
      end if;
    end for;
    Error.addInternalError(getInstanceName() + ": --resizableArrays: the connection sets do not converge.", sourceInfo());
    fail();
  end computePieces;

  // ---------------------------------------------------------------------------
  // connection sets: union-find over the pieces and their dimensions
  // ---------------------------------------------------------------------------

  uniontype Sets
    record SETS
      Vector<Integer> pieceVertex;
      Vector<Box> pieceBox;
      Vector<Integer> pieceDim0 "the first dimension node of the piece";
      Vector<Integer> parent "of the pieces";
      Vector<Integer> dimParent;
      Vector<Sym> dimOff "coordinate of the parent - coordinate of the node";
      Vector<Boolean> collapsed;
      array<list<Integer>> vertexPieces;
    end SETS;
  end Sets;

  function addPiece
    input Sets sets;
    input Integer v;
    input Box box;
    output Integer p;
  protected
    Integer n0;
  algorithm
    Vector.push(sets.pieceVertex, v);
    Vector.push(sets.pieceBox, box);
    p := Vector.size(sets.pieceVertex);
    Vector.push(sets.parent, p);
    n0 := Vector.size(sets.dimParent) + 1;
    Vector.push(sets.pieceDim0, n0);
    for d in 1:listLength(box) loop
      Vector.push(sets.dimParent, n0 + d - 1);
      Vector.push(sets.dimOff, symInt(0));
      Vector.push(sets.collapsed, false);
    end for;
    arrayUpdate(sets.vertexPieces, v, List.appendElt(p, sets.vertexPieces[v]));
  end addPiece;

  function dimNode
    input Sets sets;
    input Integer p;
    input Integer d;
    output Integer n = Vector.get(sets.pieceDim0, p) + d - 1;
  end dimNode;

  function pieceFind
    input Sets sets;
    input output Integer p;
  algorithm
    while Vector.get(sets.parent, p) <> p loop
      p := Vector.get(sets.parent, p);
    end while;
  end pieceFind;

  function pieceUnion
    input Sets sets;
    input Integer p;
    input Integer q;
  protected
    Integer rp = pieceFind(sets, p), rq = pieceFind(sets, q);
  algorithm
    if rp <> rq then
      Vector.update(sets.parent, rq, rp);
    end if;
  end pieceUnion;

  function dimFind
    input Sets sets;
    input Integer x;
    input list<Aff> facts;
    output Integer root = x;
    output Sym off = symInt(0);
  algorithm
    while Vector.get(sets.dimParent, root) <> root loop
      off := symAdd(off, Vector.get(sets.dimOff, root), facts);
      root := Vector.get(sets.dimParent, root);
    end while;
  end dimFind;

  function dimUnion
    "coordinate y = coordinate x + d. Returns the shift if x and y are already in
     the same class (0 if consistent)."
    input Sets sets;
    input Integer x;
    input Integer y;
    input Sym d;
    input list<Aff> facts;
    output Option<Sym> shift = NONE();
  protected
    Integer rx, ry;
    Sym ox, oy;
  algorithm
    (rx, ox) := dimFind(sets, x, facts);
    (ry, oy) := dimFind(sets, y, facts);
    if rx == ry then
      shift := SOME(symSub(ox, symAdd(d, oy, facts), facts));
    else
      Vector.update(sets.dimParent, ry, rx);
      Vector.update(sets.dimOff, ry, symSub(symSub(ox, d, facts), oy, facts));
    end if;
  end dimUnion;

  function pieceOf
    input Sets sets;
    input Integer v;
    input Box box;
    input Vector<Vertex> vertices;
    input DAE.ElementSource source;
    input list<Aff> facts;
    output Integer p = 0;
  algorithm
    for q in sets.vertexPieces[v] loop
      if boxContains(Vector.get(sets.pieceBox, q), box, facts) then
        p := q;
        return;
      end if;
    end for;
    unsupported("the connection of " + vertexName(vertices, v) + boxString(box) + " (no matching piece)", source);
  end pieceOf;

  function addEdgeToSets
    input Sets sets;
    input Edge e;
    input Vector<Vertex> vertices;
    input list<Aff> facts;
  protected
    Box pre, qbox;
    Integer p, ndom, dp, dq;
    list<Integer> dps, dqs;
    array<Integer> ia, ib;
    array<Sym> oa, ob;
    Option<Sym> shift;
    Sym s;
    Boolean found = false;
  algorithm
    ia := listArray(e.a.iters); ib := listArray(e.b.iters);
    oa := listArray(e.a.offs); ob := listArray(e.b.offs);
    ndom := listLength(e.dom);
    for q in sets.vertexPieces[e.b.vertex] loop
      qbox := Vector.get(sets.pieceBox, q);
      if not sideConstIn(e.b, qbox, facts) then
        continue;
      end if;
      pre := sidePreimage(e.b, e.dom, qbox, facts);
      if boxEmpty(pre, facts) == YES then
        continue;
      end if;
      found := true;
      p := pieceOf(sets, e.a.vertex, sideImage(e.a, pre, facts), vertices, e.source, facts);
      pieceUnion(sets, p, q);
      for j in 1:ndom loop
        dps := list(d for d guard ia[d] == j in 1:arrayLength(ia));
        dqs := list(d for d guard ib[d] == j in 1:arrayLength(ib));
        if listLength(dps) > 1 or listLength(dqs) > 1 then
          unsupported("an iterator in two dimensions of a connector", e.source);
        end if;
        if not listEmpty(dps) and not listEmpty(dqs) then
          dp := listHead(dps);
          dq := listHead(dqs);
          shift := dimUnion(sets, dimNode(sets, p, dp), dimNode(sets, q, dq), symSub(ob[dq], oa[dp], facts), facts);
          if isSome(shift) then
            SOME(s) := shift;
            if not symEq(s, symInt(0)) then
              if symEq(s, symInt(1)) or symEq(s, symInt(-1)) then
                Vector.update(sets.collapsed, dimNode(sets, p, dp), true);
              else
                unsupported("connections shifted by " + symString(s) + " around a cycle", e.source);
              end if;
            end if;
          end if;
        elseif not listEmpty(dps) then
          Vector.update(sets.collapsed, dimNode(sets, p, listHead(dps)), true);
        elseif not listEmpty(dqs) then
          Vector.update(sets.collapsed, dimNode(sets, q, listHead(dqs)), true);
        end if;
      end for;
    end for;
    // a constant index that lies in no piece for certain would lose the connection
    if not found and boxEmpty(e.dom, facts) <> YES then
      unsupported("the connection of " + vertexName(vertices, e.b.vertex) + boxString(sideImage(e.b, e.dom, facts)) + " (no matching piece)", e.source);
    end if;
  end addEdgeToSets;

  function readdMerged
    "the merged arrays back as members: a piece of x for every piece of y in its image"
    input Sets sets;
    input list<Merge> merges;
    input Vector<Vertex> vertices;
    input list<Aff> facts;
  protected
    Box img, qbox;
    array<Iv> ivs;
    Integer px, d, dq;
    Sym c;
  algorithm
    for m in merges loop
      img := mergedImage(vertexBox(vertices, m.x), m.tr, facts);
      for q in sets.vertexPieces[m.y] loop
        qbox := Vector.get(sets.pieceBox, q);
        if boxContains(img, qbox, facts) then
          ivs := arrayCreate(listLength(m.tr), IV(symInt(1), symInt(1)));
          dq := 0;
          for t in m.tr loop
            (d, c) := t;
            dq := dq + 1;
            ivs[d] := IV(symSub(ivLo(listGet(qbox, dq)), c, facts), symSub(ivHi(listGet(qbox, dq)), c, facts));
          end for;
          px := addPiece(sets, m.x, arrayList(ivs));
          pieceUnion(sets, q, px);
          dq := 0;
          for t in m.tr loop
            (d, c) := t;
            dq := dq + 1;
            // coordinate px = coordinate q - c
            _ := dimUnion(sets, dimNode(sets, q, dq), dimNode(sets, px, d), symNeg(c, facts), facts);
          end for;
        elseif boxEmpty(boxInter(img, qbox, facts), facts) <> YES then
          Error.addInternalError(getInstanceName() + ": --resizableArrays: piece " + boxString(qbox) + " of " +
            vertexName(vertices, m.y) + " is partly in the image of " + vertexName(vertices, m.x), sourceInfo());
          fail();
        end if;
      end for;
    end for;
  end readdMerged;

  function connectionSets
    input Vector<Vertex> vertices;
    input list<Edge> edges;
    input list<tuple<Integer, Box>> extraSplits = {} "boxes of vertices the pieces have to respect";
    output Sets sets;
    output list<Aff> facts;
  protected
    array<Boolean> alive;
    list<Merge> merges;
    list<Edge> el = edges;
    array<list<Box>> pieces;
    UnorderedMap<Integer, Merge> merged_by_x;
    list<tuple<Integer, Box>> splits;
    Integer v;
    Box b;
    Merge m;
  algorithm
    facts := indexFacts(vertices, el);
    alive := arrayCreate(Vector.size(vertices), true);
    (el, merges) := contract(vertices, alive, el, facts);
    (el, alive) := reduceSelfShifts(vertices, alive, el, facts);
    // the extra boxes of merged vertices are boxes of the vertices they are merged into
    merged_by_x := UnorderedMap.new<Merge>(Util.id, intEq);
    for mg in merges loop
      UnorderedMap.add(mg.x, mg, merged_by_x);
    end for;
    splits := list((mg.y, mergedImage(vertexBox(vertices, mg.x), mg.tr, facts)) for mg in merges);
    for sp in extraSplits loop
      (v, b) := sp;
      if UnorderedMap.contains(v, merged_by_x) then
        m := UnorderedMap.getOrFail(v, merged_by_x);
        splits := (m.y, mergedImage(b, m.tr, facts)) :: splits;
      else
        splits := (v, b) :: splits;
      end if;
    end for;
    pieces := computePieces(vertices, alive, el, splits, facts);
    sets := SETS(Vector.new<Integer>(), Vector.new<Box>(), Vector.new<Integer>(), Vector.new<Integer>(),
                 Vector.new<Integer>(), Vector.new<Sym>(), Vector.new<Boolean>(),
                 arrayCreate(Vector.size(vertices), {}));
    for v in 1:arrayLength(pieces) loop
      for b in pieces[v] loop
        addPiece(sets, v, b);
      end for;
    end for;
    for e in el loop
      addEdgeToSets(sets, e, vertices, facts);
    end for;
    readdMerged(sets, merges, vertices, facts);
  end connectionSets;

  // ---------------------------------------------------------------------------
  // from the flat model to the graph
  // ---------------------------------------------------------------------------

  uniontype SubEntry
    "a subscript of one side of a connect: an index (iterator + offset or a
     constant), or a slice that is paired with a slice of the other side"
    record FIXED
      Integer it;
      Sym off;
    end FIXED;
    record SLICED
      Sym lo;
      Sym hi;
    end SLICED;
  end SubEntry;

  type VertexList = list<Integer>;

  uniontype Context
    record CONTEXT
      Vector<Vertex> vertices;
      UnorderedMap<String, Integer> vertexIndex;
      UnorderedMap<String, Expression> params "size parameters by name";
      UnorderedMap<String, Variable> variables;
      UnorderedSet<String> literal "vertex keys of the connector arrays connected only with literal indices";
      UnorderedMap<String, list<Integer>> elements "vertex key of such a connector array -> the vertices of its elements";
      UnorderedMap<String, Aff> aliases "size parameters equal to others because their arrays are connected";
    end CONTEXT;
  end Context;

  function isConnection
    input Equation eq;
    output Boolean isConn;
  algorithm
    isConn := match eq
      case Equation.CONNECT() then true;
      case Equation.FOR() then List.any(eq.body, isConnection);
      case Equation.IF() then List.any(eq.branches, isConnectionBranch);
      else false;
    end match;
  end isConnection;

  function isConnectionBranch
    input Equation.Branch branch;
    output Boolean isConn;
  algorithm
    isConn := match branch
      case Equation.Branch.BRANCH() then List.any(branch.body, isConnection);
      else false;
    end match;
  end isConnectionBranch;

  function removeConnections
    "the equations of a connection equation that are no connections, e.g.
     local_set = 0 in the else branch of if use_set then connect(set, local_set)"
    input Equation eq;
    input Context ctx;
    output list<Equation> res;
  protected
    list<Equation.Branch> branches = {};
    list<Equation> body;
    Expression cond;
  algorithm
    res := match eq
      case Equation.CONNECT() then {};

      case Equation.FOR()
        algorithm
          body := List.flatten(list(removeConnections(e, ctx) for e in eq.body));
        then if listEmpty(body) then {} else {Equation.FOR(eq.iterator, eq.range, body, eq.scope, eq.source)};

      case Equation.IF()
        algorithm
          for b in eq.branches loop
            () := match b
              case Equation.Branch.BRANCH()
                algorithm
                  cond := SimplifyExp.simplify(Expression.map(b.condition, function resolveBooleanParameter(ctx = ctx)));
                  body := List.flatten(list(removeConnections(e, ctx) for e in b.body));
                  if not Expression.isFalse(cond) then
                    branches := Equation.Branch.BRANCH(cond, b.conditionVar, body) :: branches;
                  end if;
                then ();
              else algorithm
                branches := b :: branches;
                cond := Expression.BOOLEAN(false);
              then ();
            end match;
            if Expression.isTrue(cond) then
              break;
            end if;
          end for;
          branches := listReverseInPlace(branches);
        then match branches
          case {Equation.Branch.BRANCH(condition = Expression.BOOLEAN(value = true), body = body)} then body;
          case _ guard List.all(branches, isEmptyBranch) then {};
          else {Equation.IF(branches, eq.scope, eq.source)};
        end match;

      else {eq};
    end match;
  end removeConnections;

  function isEmptyBranch
    input Equation.Branch branch;
    output Boolean b;
  algorithm
    b := match branch
      case Equation.Branch.BRANCH() then listEmpty(branch.body);
      else false;
    end match;
  end isEmptyBranch;

  function crefDims
    input ComponentRef cr;
    output list<Dimension> dims = {};
  protected
    ComponentRef c = cr;
  algorithm
    while not ComponentRef.isEmpty(c) loop
      dims := listAppend(Type.arrayDims(ComponentRef.nodeType(c)), dims);
      c := ComponentRef.rest(c);
    end while;
  end crefDims;

  function resolveAlias
    "a parameter of an array of components with the same value for all elements
     (e.g. s[i].N for s[M](each N = K)) is that value"
    input ComponentRef cref;
    input Context ctx;
    output Option<Expression> alias = NONE();
  protected
    Option<Variable> ovar;
    Variable var;
    Option<Expression> obexp;
    Expression bexp;
  algorithm
    // an integer parameter bound to an affine expression of other parameters
    // (e.g. s.N = N for s(N = N)) is that expression
    ovar := UnorderedMap.get(ComponentRef.toString(cref), ctx.variables);
    if isSome(ovar) then
      SOME(var) := ovar;
      obexp := Binding.getExpOpt(var.binding);
      if isSome(obexp) and Type.isInteger(var.ty) then
        SOME(bexp) := obexp;
        if Expression.isInteger(bexp) and Variable.variability(var) <= Variability.STRUCTURAL_PARAMETER then
          alias := SOME(bexp);
          return;
        end if;
        // only an expression of resizable and structural parameters and constants, like NFFlatten.resizableDimensionAlias
        if not Expression.isInteger(bexp) and isAffineExp(bexp) and onlyResizableCrefs(bexp) then
          alias := SOME(bexp);
          return;
        end if;
      end if;
    end if;

    if ComponentRef.isInComponentArray(cref) then
      ovar := UnorderedMap.get(ComponentRef.toString(ComponentRef.stripSubscriptsAll(cref)), ctx.variables);
      if isSome(ovar) then
        SOME(var) := ovar;
        obexp := Binding.getExpOpt(var.binding);
        if isSome(obexp) then
          SOME(bexp) := obexp;
          alias := Expression.uniformArrayElement(bexp);
        end if;
      end if;
    end if;
  end resolveAlias;

  function resolveBooleanParameter
    "a Boolean parameter with the same literal value for all elements of its
     array of components (e.g. b[i].use_reset) is that value"
    input Expression exp;
    input Context ctx;
    output Expression res = exp;
  protected
    Expression e;
  algorithm
    if Expression.isCref(exp) and Type.isBoolean(Expression.typeOf(exp)) then
      res := match resolveAlias(Expression.toCref(exp), ctx)
        case SOME(e) guard Expression.isBoolean(e) then e;
        else exp;
      end match;
    end if;
  end resolveBooleanParameter;

  function onlyResizableCrefs
    input Expression exp;
    output Boolean b = not Expression.contains(exp, isNonResizableCref);
  end onlyResizableCrefs;

  function isNonResizableCref
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then not (ComponentRef.isResizable(exp.cref) or
        ComponentRef.nodeVariability(exp.cref) <= Variability.STRUCTURAL_PARAMETER);
      else false;
    end match;
  end isNonResizableCref;

  function isAffineExp
    "an integer expression of crefs, +, - and multiplication with integers"
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.INTEGER() then true;
      case Expression.CREF() then not ComponentRef.isIterator(exp.cref) and Type.isInteger(exp.ty);
      case Expression.BINARY() guard exp.operator.op == Op.ADD or exp.operator.op == Op.SUB
        then isAffineExp(exp.exp1) and isAffineExp(exp.exp2);
      case Expression.BINARY() guard exp.operator.op == Op.MUL
        then isAffineExp(exp.exp1) and isAffineExp(exp.exp2) and
             (Expression.isInteger(exp.exp1) or Expression.isInteger(exp.exp2));
      case Expression.UNARY() guard exp.operator.op == Op.UMINUS then isAffineExp(exp.exp);
      else false;
    end match;
  end isAffineExp;

  function expToAff
    "an integer expression as affine expression; iterators become #<position in
     the domain>, other crefs size parameters"
    input Expression exp;
    input list<String> iterNames;
    input Context ctx;
    input DAE.ElementSource source;
    output Aff a;
  algorithm
    a := match exp
      local
        Option<Expression> alias;
        Expression e;
        Aff a1, a2;
        String name;
        Integer pos;

      case Expression.INTEGER() then affInt(exp.value);

      case Expression.CREF() guard ComponentRef.isIterator(exp.cref)
        algorithm
          name := ComponentRef.firstName(exp.cref);
          pos := 0;
          for i in 1:listLength(iterNames) loop
            if listGet(iterNames, i) == name then
              pos := i;
            end if;
          end for;
          if pos == 0 then
            unsupported("the iterator " + name + " in " + Expression.toString(exp), source);
          end if;
        then affParam("#" + intString(pos));

      case Expression.CREF()
        algorithm
          alias := resolveAlias(exp.cref, ctx);
          if isSome(alias) then
            SOME(e) := alias;
            a1 := expToAff(e, iterNames, ctx, source);
          else
            name := ComponentRef.toString(exp.cref);
            UnorderedMap.tryAdd(name, exp, ctx.params);
            a1 := UnorderedMap.getOrDefault(name, ctx.aliases, affParam(name));
          end if;
        then a1;

      case Expression.BINARY()
        algorithm
          a1 := expToAff(exp.exp1, iterNames, ctx, source);
          a2 := expToAff(exp.exp2, iterNames, ctx, source);
          a1 := match exp.operator.op
            case Op.ADD then affAdd(a1, a2);
            case Op.SUB then affSub(a1, a2);
            case Op.MUL guard affIsConst(a1) then affScale(a2, a1.c);
            case Op.MUL guard affIsConst(a2) then affScale(a1, a2.c);
            else algorithm
              unsupported("the expression " + Expression.toString(exp) + " (not affine)", source);
            then fail();
          end match;
        then a1;

      case Expression.UNARY() guard exp.operator.op == Op.UMINUS
        then affNeg(expToAff(exp.exp, iterNames, ctx, source));

      else algorithm
        unsupported("the expression " + Expression.toString(exp) + " in a connection index or range", source);
      then fail();
    end match;
  end expToAff;

  function expToSym
    "an expression without iterators"
    input Expression exp;
    input Context ctx;
    input DAE.ElementSource source;
    output Sym s = symAff(expToAff(exp, {}, ctx, source));
  end expToSym;

  function dimToSym
    input Dimension dim;
    input Context ctx;
    input DAE.ElementSource source;
    output Sym s;
  algorithm
    s := match dim
      case Dimension.RESIZABLE() then expToSym(dim.exp, ctx, source);
      case Dimension.INTEGER() then symInt(dim.size);
      case Dimension.EXP() then expToSym(dim.exp, ctx, source);
      case _ guard Dimension.isKnown(dim) then symInt(Dimension.size(dim));
      else algorithm
        unsupported("the dimension " + Dimension.toString(dim) + " of a connector", source);
      then fail();
    end match;
  end dimToSym;

  function vertexOf
    "the vertex of a connector (unsubscripted), created if it does not exist"
    input ComponentRef connCref;
    input DAE.ElementSource source;
    input Context ctx;
    output Integer v;
  protected
    Connector conn = Connector.fromCref(connCref, ComponentRef.nodeType(connCref), source);
    String key = vertexKey(ComponentRef.toString(connCref), Connector.isOutside(conn));
    Option<Integer> ov;
  algorithm
    ov := UnorderedMap.get(key, ctx.vertexIndex);
    if isSome(ov) then
      SOME(v) := ov;
    else
      Vector.push(ctx.vertices, VERTEX(key, SOME(conn),
        list(IV(symInt(1), dimToSym(d, ctx, source)) for d in crefDims(connCref))));
      v := Vector.size(ctx.vertices);
      UnorderedMap.add(key, v, ctx.vertexIndex);
    end if;
  end vertexOf;

  function vertexKey
    "a vertex for each face of a connector: inside and outside elements of a
     connector are in different connection sets"
    input String name;
    input Boolean outside;
    output String key = name + (if outside then "$outside" else "$inside");
  end vertexKey;

  function literalConnectors
    "The vertex keys of the connector arrays of literal size that are only
     connected with literal indices, outside of for loops and if equations
     (e.g. -d=mergeComponents collects components into arrays but keeps their
     connections). They get a vertex for each element: connecting single
     elements of one array vertex would split it into one piece per element."
    input list<Equation> conns;
    output UnorderedSet<String> literal = UnorderedSet.new(stringHashDjb2, stringEq);
  protected
    UnorderedSet<String> other = UnorderedSet.new(stringHashDjb2, stringEq);
  algorithm
    for eq in conns loop
      () := match eq
        case Equation.CONNECT() algorithm
          addLiteralSide(eq.lhs, eq.source, literal, other);
          addLiteralSide(eq.rhs, eq.source, literal, other);
        then ();
        else algorithm
          Equation.apply(eq, function addOtherSides(other = other));
        then ();
      end match;
    end for;
    for key in UnorderedSet.toList(other) loop
      UnorderedSet.remove(key, literal);
    end for;
  end literalConnectors;

  function addLiteralSide
    input Expression exp;
    input DAE.ElementSource source;
    input UnorderedSet<String> literal;
    input UnorderedSet<String> other;
  protected
    ComponentRef cr = ComponentRef.fillSubscripts(Expression.toCref(exp)), conn_cr;
    list<Subscript> subs = ComponentRef.subscriptsAllFlat(cr);
    list<Dimension> dims;
    String key;
  algorithm
    conn_cr := ComponentRef.stripSubscriptsAll(cr);
    dims := crefDims(conn_cr);
    key := vertexKeyOf(conn_cr, source);
    if not listEmpty(subs) and listLength(subs) == listLength(dims)
       and List.all(subs, isIntegerIndex) and List.all(dims, isIntegerDim) then
      UnorderedSet.add(key, literal);
    else
      UnorderedSet.add(key, other);
    end if;
  end addLiteralSide;

  function addOtherSides
    "the connectors of a connection in a for loop or if equation"
    input Equation eq;
    input UnorderedSet<String> other;
  algorithm
    () := match eq
      case Equation.CONNECT() algorithm
        UnorderedSet.add(vertexKeyOf(ComponentRef.stripSubscriptsAll(Expression.toCref(eq.lhs)), eq.source), other);
        UnorderedSet.add(vertexKeyOf(ComponentRef.stripSubscriptsAll(Expression.toCref(eq.rhs)), eq.source), other);
      then ();
      else ();
    end match;
  end addOtherSides;

  function vertexKeyOf
    "the vertex key of a connector (unsubscripted)"
    input ComponentRef connCref;
    input DAE.ElementSource source;
    output String key = vertexKey(ComponentRef.toString(connCref),
      Connector.isOutside(Connector.fromCref(connCref, ComponentRef.nodeType(connCref), source)));
  end vertexKeyOf;

  function isIntegerIndex
    input Subscript sub;
    output Boolean res;
  algorithm
    res := match sub
      case Subscript.INDEX(index = Expression.INTEGER()) then true;
      else false;
    end match;
  end isIntegerIndex;

  function isIntegerDim
    input Dimension dim;
    output Boolean res;
  algorithm
    res := match dim
      case Dimension.INTEGER() then true;
      else false;
    end match;
  end isIntegerDim;

  function elementKey
    "the vertex key of an element of a connector array"
    input String key;
    input list<Integer> indices;
    output String elemKey = key + "[" + stringDelimitList(list(intString(i) for i in indices), ",") + "]";
  end elementKey;

  function indexTuples
    "all indices of an array of the given sizes, the last one fastest"
    input list<Integer> sizes;
    output list<list<Integer>> tuples;
  algorithm
    tuples := match sizes
      local
        Integer n;
        list<Integer> rest;
      case {} then {{}};
      case n :: rest then List.flatten(list(list(i :: t for t in indexTuples(rest)) for i in 1:n));
    end match;
  end indexTuples;

  function elementVertices
    "the vertices of the elements of a connector array of literal size, created
     if they do not exist: the connector array with the box of one element"
    input ComponentRef connCref;
    input DAE.ElementSource source;
    input Context ctx;
    output list<Integer> vs = {};
  protected
    Connector conn = Connector.fromCref(connCref, ComponentRef.nodeType(connCref), source);
    String key = vertexKey(ComponentRef.toString(connCref), Connector.isOutside(conn)), elem_key;
    Option<list<Integer>> ovs = UnorderedMap.get(key, ctx.elements);
    list<Integer> sizes;
  algorithm
    if isSome(ovs) then
      SOME(vs) := ovs;
    else
      sizes := list(Dimension.size(d) for d in crefDims(connCref));
      for idx in indexTuples(sizes) loop
        elem_key := elementKey(key, idx);
        Vector.push(ctx.vertices, VERTEX(elem_key, SOME(conn), list(IV(symInt(i), symInt(i)) for i in idx)));
        UnorderedMap.add(elem_key, Vector.size(ctx.vertices), ctx.vertexIndex);
        vs := Vector.size(ctx.vertices) :: vs;
      end for;
      vs := listReverseInPlace(vs);
      UnorderedMap.add(key, vs, ctx.elements);
    end if;
  end elementVertices;

  function connectorVertices
    "the vertex of a connector (unsubscripted), or the vertices of its elements"
    input ComponentRef connCref;
    input DAE.ElementSource source;
    input Context ctx;
  algorithm
    if UnorderedSet.contains(vertexKeyOf(connCref, source), ctx.literal) then
      elementVertices(connCref, source, ctx);
    else
      vertexOf(connCref, source, ctx);
    end if;
  end connectorVertices;

  function sideVertexOf
    "the vertex of one side of a connection: the connector array, or the
     element of a connector array with element vertices"
    input ComponentRef cref "with all subscripts";
    input list<Subscript> subs;
    input DAE.ElementSource source;
    input Context ctx;
    output Integer v;
  protected
    ComponentRef conn_cr = ComponentRef.stripSubscriptsAll(cref);
    String key = vertexKeyOf(conn_cr, source);
  algorithm
    if UnorderedSet.contains(key, ctx.literal) then
      elementVertices(conn_cr, source, ctx);
      v := UnorderedMap.getSafe(elementKey(key, list(integerIndex(s) for s in subs)), ctx.vertexIndex, sourceInfo());
    else
      v := vertexOf(conn_cr, source, ctx);
    end if;
  end sideVertexOf;

  function integerIndex
    input Subscript sub;
    output Integer i;
  algorithm
    Subscript.INDEX(index = Expression.INTEGER(value = i)) := sub;
  end integerIndex;

  function lookupConnector
    "the vertex of a connector given with its subscripts: the connector array,
     or the element of a connector array with element vertices"
    input ComponentRef cref;
    input Boolean outside;
    input Context ctx;
    output Option<Integer> ov;
  protected
    String key = vertexKey(ComponentRef.toString(ComponentRef.stripSubscriptsAll(cref)), outside);
    list<Subscript> subs;
  algorithm
    ov := UnorderedMap.get(key, ctx.vertexIndex);
    if isNone(ov) and UnorderedMap.contains(key, ctx.elements) then
      subs := ComponentRef.subscriptsAllFlat(cref);
      if List.all(subs, isIntegerIndex) then
        ov := UnorderedMap.get(elementKey(key, list(integerIndex(s) for s in subs)), ctx.vertexIndex);
      end if;
    end if;
  end lookupConnector;

  function connectSide
    input Expression exp;
    input list<String> iterNames;
    input DAE.ElementSource source;
    input Context ctx;
    output Integer v;
    output list<SubEntry> entries = {};
  protected
    ComponentRef cr;
    list<Subscript> subs;
    Box box;
    Iv viv;
    Aff a, rest;
    Integer it, c;
    String n;
    Expression range;
  algorithm
    cr := ComponentRef.fillSubscripts(Expression.toCref(exp));
    subs := ComponentRef.subscriptsAllFlat(cr);
    v := sideVertexOf(cr, subs, source, ctx);
    box := vertexBox(ctx.vertices, v);
    if listLength(subs) <> listLength(box) then
      unsupported("the subscripts of " + Expression.toString(exp), source);
    end if;
    for s in subs loop
      viv :: box := box;
      entries := match s
        case Subscript.INDEX()
          algorithm
            a := expToAff(s.index, iterNames, ctx, source);
            it := 0;
            rest := a;
            for t in a.k loop
              (n, c) := t;
              if stringGet(n, 1) == 35 /* # */ then
                if it <> 0 or c <> 1 then
                  unsupported("the index " + Expression.toString(s.index), source);
                end if;
                it := stringInt(substring(n, 2, stringLength(n)));
                rest := affSub(a, affParam(n));
              end if;
            end for;
          then FIXED(it, symAff(rest)) :: entries;
        case Subscript.SLICE(slice = range as Expression.RANGE())
          algorithm
            checkStep(range.step, source);
          then SLICED(expToSym(range.start, ctx, source), expToSym(range.stop, ctx, source)) :: entries;
        case Subscript.WHOLE() then SLICED(viv.lo, viv.hi) :: entries;
        else algorithm
          unsupported("the subscript " + Subscript.toString(s) + " in " + Expression.toString(exp), source);
        then fail();
      end match;
    end for;
    entries := listReverseInPlace(entries);
  end connectSide;

  function checkStep
    input Option<Expression> step;
    input DAE.ElementSource source;
  algorithm
    _ := match step
      case NONE() then ();
      case SOME(Expression.INTEGER(1)) then ();
      else algorithm
        unsupported("a range with a step", source);
      then fail();
    end match;
  end checkStep;

  function collectEdges
    input Equation eq;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input output list<Edge> edges;
  protected
    Sym lo, hi;
    list<Box> doms;
    list<Equation> body;
  algorithm
    edges := match eq
      local
        Expression range;
      case Equation.CONNECT()
        then makeEdge(eq.lhs, eq.rhs, iterNames, dom, eq.source, ctx) :: edges;

      case Equation.FOR(range = SOME(range as Expression.RANGE()))
        algorithm
          checkStep(range.step, eq.source);
          lo := expToSym(range.start, ctx, eq.source);
          hi := expToSym(range.stop, ctx, eq.source);
          for e in eq.body loop
            edges := collectEdges(e, listAppend(iterNames, {InstNode.name(eq.iterator)}),
              listAppend(dom, {IV(lo, hi)}), ctx, edges);
          end for;
        then edges;

      case Equation.IF()
        algorithm
          for b in ifDomains(eq.branches, eq.source, iterNames, dom, ctx) loop
            (doms, body) := b;
            for d in doms loop
              for e in body loop
                edges := collectEdges(e, iterNames, d, ctx, edges);
              end for;
            end for;
          end for;
        then edges;

      // the other equations of a branch, kept by removeConnections
      case _ guard not isConnection(eq) then edges;

      else algorithm
        unsupported("the connection equation " + Equation.toString(eq), Equation.source(eq));
      then fail();
    end match;
  end collectEdges;

  function ifDomains
    "the domains of the branches of an if equation in the surrounding loops: a
     branch holds where its condition holds and the ones before do not"
    input list<Equation.Branch> branches;
    input DAE.ElementSource source;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    output list<tuple<list<Box>, list<Equation>>> res = {};
  protected
    list<Box> rest = {dom};
    Expression cond;
    list<Equation> body;
  algorithm
    for branch in branches loop
      if listEmpty(rest) then
        break;
      end if;
      (cond, body) := match branch
        case Equation.Branch.BRANCH() then (branch.condition, branch.body);
        else algorithm
          unsupported("an invalid branch of an if equation", source);
        then fail();
      end match;
      res := (List.flatten(list(restrictBox(d, cond, true, iterNames, ctx, source) for d in rest)), body) :: res;
      rest := List.flatten(list(restrictBox(d, cond, false, iterNames, ctx, source) for d in rest));
    end for;
    res := listReverseInPlace(res);
  end ifDomains;

  function restrictBox
    "the parts of the box where the condition holds (or not): true, false or a
     comparison of one iterator with an affine expression in the size parameters"
    input Box box;
    input Expression cond;
    input Boolean holds;
    input list<String> iterNames;
    input Context ctx;
    input DAE.ElementSource source;
    output list<Box> res;
  protected
    Aff a, rest;
    Integer pos = 0, sign = 0, c, decided;
    String n;
    Op op;
    Operator operator;
    Sym bound;
    Iv iv;
    list<Iv> ivs;
  algorithm
    cond := SimplifyExp.simplify(Expression.map(cond, function resolveBooleanParameter(ctx = ctx)));
    if Expression.isBoolean(cond) then
      res := if Expression.isTrue(cond) == holds then {box} else {};
      return;
    end if;

    (a, operator) := match cond
      case Expression.RELATION() guard Operator.isRelational(cond.operator)
        then (affSub(expToAff(cond.exp1, iterNames, ctx, source), expToAff(cond.exp2, iterNames, ctx, source)), cond.operator);
      else algorithm
        unsupported("the condition " + Expression.toString(cond) + " of an if equation", source);
      then fail();
    end match;

    if not holds then
      operator := Operator.negate(operator);
    end if;
    op := operator.op;

    // a op 0 with a = sign * iterator + rest
    rest := a;
    for t in a.k loop
      (n, c) := t;
      if stringGet(n, 1) == 35 /* # */ then
        if pos <> 0 or abs(c) <> 1 then
          unsupported("the condition " + Expression.toString(cond) + " of an if equation", source);
        end if;
        pos := stringInt(substring(n, 2, stringLength(n)));
        sign := c;
        rest := affSub(a, affScale(affParam(n), c));
      end if;
    end for;

    if pos == 0 then
      // no iterator: decided for all values of the size parameters or unsupported
      decided := match op
        case Op.LESS then affLe(a, affInt(-1), {});
        case Op.LESSEQ then affLe(a, affInt(0), {});
        case Op.GREATER then affLe(affInt(1), a, {});
        case Op.GREATEREQ then affLe(affInt(0), a, {});
        case Op.EQUAL then if affIsConst(a) then (if a.c == 0 then YES else NO) else MAYBE;
        case Op.NEQUAL then if affIsConst(a) then (if a.c == 0 then NO else YES) else MAYBE;
        else MAYBE;
      end match;
      if decided == MAYBE then
        unsupported("the condition " + Expression.toString(cond) + " of an if equation", source);
      end if;
      res := if decided == YES then {box} else {};
      return;
    end if;

    // iterator op bound
    if sign < 0 then
      op := match op
        case Op.LESS then Op.GREATER;
        case Op.LESSEQ then Op.GREATEREQ;
        case Op.GREATER then Op.LESS;
        case Op.GREATEREQ then Op.LESSEQ;
        else op;
      end match;
      bound := symAff(rest);
    else
      bound := symAff(affNeg(rest));
    end if;

    iv := listGet(box, pos);
    ivs := match op
      case Op.LESS then {IV(iv.lo, symMin(iv.hi, symAddInt(bound, -1, {}), {}))};
      case Op.LESSEQ then {IV(iv.lo, symMin(iv.hi, bound, {}))};
      case Op.GREATER then {IV(symMax(iv.lo, symAddInt(bound, 1, {}), {}), iv.hi)};
      case Op.GREATEREQ then {IV(symMax(iv.lo, bound, {}), iv.hi)};
      case Op.EQUAL then {IV(symMax(iv.lo, bound, {}), symMin(iv.hi, bound, {}))};
      case Op.NEQUAL then {IV(iv.lo, symMin(iv.hi, symAddInt(bound, -1, {}), {})),
                           IV(symMax(iv.lo, symAddInt(bound, 1, {}), {}), iv.hi)};
    end match;
    res := list(List.set(box, pos, i) for i guard ivEmpty(i, {}) <> YES in ivs);
  end restrictBox;

  function makeEdge
    "the edge between two connectors (or connector arrays, paired slice by slice)
     in the domain of the surrounding loops"
    input Expression lhs;
    input Expression rhs;
    input list<String> iterNames;
    input Box dom;
    input DAE.ElementSource source;
    input Context ctx;
    output Edge edge;
  protected
    Integer va, vb, it;
    list<SubEntry> ea, eb, sa, sb;
    list<Integer> ia, ib;
    list<Sym> oa, ob;
    Box d, slice_ivs;
    Sym len_a, len_b;
    list<Aff> facts = {};
  algorithm
          (va, ea) := connectSide(lhs, iterNames, source, ctx);
          (vb, eb) := connectSide(rhs, iterNames, source, ctx);
          sa := list(e for e guard isSliced(e) in ea);
          sb := list(e for e guard isSliced(e) in eb);
          if listLength(sa) <> listLength(sb) then
            unsupported("connecting arrays with different numbers of dimensions", source);
          end if;
          // every pair of slices gets a new iterator 1:n
          slice_ivs := {};
          it := listLength(dom);
          for p in List.zip(sa, sb) loop
            len_a := symSub(sliceHi(Util.tuple21(p)), sliceLo(Util.tuple21(p)), facts);
            len_b := symSub(sliceHi(Util.tuple22(p)), sliceLo(Util.tuple22(p)), facts);
            if not symEq(len_a, len_b) and addSizeAlias(len_a, len_b, ctx) then
              // resolve builds the edges again with the alias
              len_b := len_a;
            elseif not symEq(len_a, len_b) then
              unsupported("connecting slices whose sizes " + symString(len_a) + " + 1 and " + symString(len_b) +
                " + 1 are not equal symbolically", source);
            end if;
            slice_ivs := IV(symInt(1), symAddInt(len_a, 1, facts)) :: slice_ivs;
          end for;
          d := listAppend(dom, listReverse(slice_ivs));
          (ia, oa) := sideDims(ea, it, facts);
          (ib, ob) := sideDims(eb, it, facts);
          edge := EDGE(d, SIDE(va, ia, oa), SIDE(vb, ib, ob), source);
  end makeEdge;

  function addSizeAlias
    "Connected slices with sizes of the same value but different parameters
     have to have equal sizes: one size parameter becomes an expression of the
     others, e.g. b.n = a.n for connect(a.x, b.x) with x[n]."
    input Sym a;
    input Sym b;
    input Context ctx;
    output Boolean added = false;
  protected
    Aff d, rest;
    String name;
    Integer k;
    Option<Variable> ovar;
    Variable var;
  algorithm
    if not (symIsAff(a) and symIsAff(b)) or not equalValues(a, b, ctx.params) then
      return;
    end if;
    d := affSub(symGetAff(b), symGetAff(a));
    for t in d.k loop
      (name, k) := t;
      ovar := UnorderedMap.get(name, ctx.variables);
      if abs(k) == 1 and isSome(ovar) then
        SOME(var) := ovar;
        if Util.applyOptionOrDefault(Binding.getExpOpt(var.binding), Expression.isInteger, false) then
          // d = k * name + rest = 0
          rest := affSub(d, affScale(affParam(name), k));
          rest := if k == 1 then affNeg(rest) else rest;
          for n in UnorderedMap.keyList(ctx.aliases) loop
            UnorderedMap.add(n, affSubstitute(UnorderedMap.getOrFail(n, ctx.aliases), name, rest), ctx.aliases);
          end for;
          UnorderedMap.add(name, rest, ctx.aliases);
          added := true;
          return;
        end if;
      end if;
    end for;
  end addSizeAlias;

  function affSubstitute
    input Aff a;
    input String name;
    input Aff value;
    output Aff res = a;
  protected
    String n;
    Integer k;
  algorithm
    for t in a.k loop
      (n, k) := t;
      if n == name then
        res := affAdd(affSub(a, affScale(affParam(name), k)), affScale(value, k));
        return;
      end if;
    end for;
  end affSubstitute;

  function equalValues
    "the bounds have the same value for the actual values of the size parameters"
    input Sym a;
    input Sym b;
    input UnorderedMap<String, Expression> params;
    output Boolean eq;
  protected
    function value
      input Sym s;
      input UnorderedMap<String, Expression> params;
      output Expression e = SimplifyExp.simplify(Expression.map(symToExp(s, params), Expression.replaceResizableParameter));
    end value;
  algorithm
    eq := match (value(a, params), value(b, params))
      local
        Integer va, vb;
      case (Expression.INTEGER(value = va), Expression.INTEGER(value = vb)) then va == vb;
      else false;
    end match;
  end equalValues;

  function applySizeAliases
    "replaces the aliased size parameters by their expressions and binds them to these"
    input output FlatModel flatModel;
    input Context ctx;
  protected
    UnorderedMap<String, Expression> values = UnorderedMap.new<Expression>(stringHashDjb2, stringEq);
    Variable var;
    list<Variable> vars = {};
    String name;
  algorithm
    if UnorderedMap.isEmpty(ctx.aliases) then
      return;
    end if;
    for name in UnorderedMap.keyList(ctx.aliases) loop
      UnorderedMap.add(name, symToExp(symAff(UnorderedMap.getOrFail(name, ctx.aliases)), ctx.params), values);
    end for;
    flatModel := replaceSizes(flatModel, values);
    for v in flatModel.variables loop
      name := ComponentRef.toString(v.name);
      if UnorderedMap.contains(name, values) then
        var := v;
        var.binding := Binding.setExp(UnorderedMap.getOrFail(name, values), var.binding);
        if Flags.isSet(Flags.DUMP_RESIZABLE) then
          Error.addCompilerNotification("--resizableArrays: " + name + " = " + Expression.toString(Binding.getExp(var.binding)) +
            " because their arrays are connected.");
        end if;
        vars := var :: vars;
      else
        vars := v :: vars;
      end if;
    end for;
    flatModel.variables := listReverseInPlace(vars);
  end applySizeAliases;

  function coalesceEdges
    "Runs of connections of single elements of two one-dimensional connector
     arrays with the same index distance, e.g. connect(r[k].n, r[k + 1].p) for
     consecutive k, become one edge over the run as if they were connected in a
     for loop: otherwise every connection splits off one piece of the arrays."
    input list<Edge> edges;
    output list<Edge> res = {};
  protected
    UnorderedMap<String, list<tuple<Integer, Edge>>> groups = UnorderedMap.new<PointEdges>(stringHashDjb2, stringEq);
    list<String> keys = {};
    list<tuple<Integer, Edge>> lst;
    Integer va, vb, ia, ib, lo, prev;
    Edge first;
    String key;
  algorithm
    for e in edges loop
      if isPointEdge(e) then
        (va, ia, vb, ib) := pointEdge(e);
        key := intString(va) + "," + intString(vb) + "," + intString(ib - ia);
        if not UnorderedMap.contains(key, groups) then
          keys := key :: keys;
        end if;
        UnorderedMap.add(key, (ia, e) :: UnorderedMap.getOrDefault(key, groups, {}), groups);
      else
        res := e :: res;
      end if;
    end for;

    for k in listReverseInPlace(keys) loop
      lst := List.sort(UnorderedMap.getSafe(k, groups, sourceInfo()), pointEdgeGt);
      (lo, first) :: lst := lst;
      prev := lo;
      for tpl in lst loop
        (ia, _) := tpl;
        if ia <> prev + 1 then
          res := runEdge(first, lo, prev) :: res;
          (lo, first) := tpl;
        end if;
        prev := ia;
      end for;
      res := runEdge(first, lo, prev) :: res;
    end for;
    res := listReverseInPlace(res);
  end coalesceEdges;

  type PointEdges = list<tuple<Integer, Edge>>;

  function isPointEdge
    "a connection of single elements of two one-dimensional connector arrays outside of loops"
    input Edge e;
    output Boolean res;
  algorithm
    res := match e
      local
        Sym oa, ob;
      case EDGE(dom = {}, a = SIDE(iters = {0}, offs = {oa}), b = SIDE(iters = {0}, offs = {ob}))
        then isIntegerSym(oa) and isIntegerSym(ob);
      else false;
    end match;
  end isPointEdge;

  function isIntegerSym
    input Sym s;
    output Boolean res = symIsAff(s) and affIsConst(symGetAff(s));
  end isIntegerSym;

  function symInteger
    input Sym s;
    output Integer i;
  algorithm
    AFF(c = i) := symGetAff(s);
  end symInteger;

  function pointEdge
    input Edge e;
    output Integer va;
    output Integer ia;
    output Integer vb;
    output Integer ib;
  protected
    Sym oa, ob;
  algorithm
    EDGE(a = SIDE(vertex = va, offs = {oa}), b = SIDE(vertex = vb, offs = {ob})) := e;
    ia := symInteger(oa);
    ib := symInteger(ob);
  end pointEdge;

  function pointEdgeGt
    input tuple<Integer, Edge> a;
    input tuple<Integer, Edge> b;
    output Boolean res = Util.tuple21(a) > Util.tuple21(b);
  end pointEdgeGt;

  function runEdge
    "the edge of the run lo..hi of point edges like first: index = iterator + offset"
    input Edge first;
    input Integer lo;
    input Integer hi;
    output Edge e;
  protected
    Integer va, vb, ia, ib;
  algorithm
    if lo == hi then
      e := first;
    else
      (va, ia, vb, ib) := pointEdge(first);
      e := EDGE({IV(symInt(lo), symInt(hi))}, SIDE(va, {1}, {symInt(0)}), SIDE(vb, {1}, {symInt(ib - ia)}), first.source);
    end if;
  end runEdge;

  function isSliced
    input SubEntry e;
    output Boolean b;
  algorithm
    b := match e case SLICED() then true; else false; end match;
  end isSliced;

  function sliceLo
    input SubEntry e;
    output Sym s;
  algorithm
    SLICED(lo = s) := e;
  end sliceLo;

  function sliceHi
    input SubEntry e;
    output Sym s;
  algorithm
    SLICED(hi = s) := e;
  end sliceHi;

  function sideDims
    "iterators and offsets of a side, the k-th slice gets iterator n + k with
     the offset lo - 1"
    input list<SubEntry> entries;
    input Integer n;
    input list<Aff> facts;
    output list<Integer> iters = {};
    output list<Sym> offs = {};
  protected
    Integer k = n;
  algorithm
    for e in entries loop
      _ := match e
        case FIXED()
          algorithm
            iters := e.it :: iters;
            offs := e.off :: offs;
          then ();
        case SLICED()
          algorithm
            k := k + 1;
            iters := k :: iters;
            offs := symAddInt(e.lo, -1, facts) :: offs;
          then ();
      end match;
    end for;
    iters := listReverseInPlace(iters);
    offs := listReverseInPlace(offs);
  end sideDims;

  // ---------------------------------------------------------------------------
  // equations
  // ---------------------------------------------------------------------------

  uniontype ConnVar
    "a variable of a connector: its cref, the number of dimensions of the
     connector and the path inside the connector"
    record CONN_VAR
      ComponentRef cref;
      Integer connDims;
      String member;
    end CONN_VAR;
  end ConnVar;

  uniontype Idx
    record IDX_EXP
      Expression exp;
    end IDX_EXP;
    record IDX_LOOP
      Integer dim;
    end IDX_LOOP;
  end Idx;

  function memberName
    "the path of a connector variable inside its connector, e.g. v for line.a.v"
    input ComponentRef var;
    input ComponentRef conn;
    output String name;
  protected
    list<String> var_names = crefNames(var);
  algorithm
    for i in 1:listLength(crefNames(conn)) loop
      var_names := List.restOrEmpty(var_names);
    end for;
    name := stringDelimitList(var_names, ".");
  end memberName;

  function crefNames
    input ComponentRef cref;
    output list<String> names = {};
  protected
    ComponentRef c = cref;
  algorithm
    while not ComponentRef.isEmpty(c) loop
      names := ComponentRef.firstName(c) :: names;
      c := ComponentRef.rest(c);
    end while;
  end crefNames;

  function connectorVariables
    "the potential, flow and stream variables of every connector array"
    input list<Variable> variables;
    input Vector<Vertex> vertices;
    input UnorderedMap<String, Integer> vertexIndex;
    input UnorderedMap<String, list<Integer>> elements "connector arrays with element vertices";
    output array<list<ConnVar>> potentials;
    output array<list<ConnVar>> flows;
    output array<list<ConnVar>> streams;
  protected
    ComponentRef c;
    Option<Integer> ov;
    Connector conn;
    Box box;
    String key;
    list<Integer> vs;
  algorithm
    potentials := arrayCreate(Vector.size(vertices), {});
    flows := arrayCreate(Vector.size(vertices), {});
    streams := arrayCreate(Vector.size(vertices), {});
    for var in listReverse(variables) loop
      if Variable.isPotential(var) or Variable.isFlow(var) or Variable.isStream(var) then
        // the connectors containing the variable, or the variable itself
        // (connector RealInput = input Real)
        c := var.name;
        while not ComponentRef.isEmpty(c) loop
          for outside in {false, true} loop
            key := vertexKey(ComponentRef.toString(c), outside);
            ov := UnorderedMap.get(key, vertexIndex);
            vs := if isSome(ov) then {Util.getOption(ov)} else UnorderedMap.getOrDefault(key, elements, {});
            for v in vs loop
              VERTEX(conn = SOME(conn), box = box) := Vector.get(vertices, v);
              if Variable.isFlow(var) then
                flows[v] := CONN_VAR(var.name, listLength(box), memberName(var.name, Connector.name(conn))) :: flows[v];
              elseif Variable.isStream(var) then
                streams[v] := CONN_VAR(var.name, listLength(box), memberName(var.name, Connector.name(conn))) :: streams[v];
              else
                potentials[v] := CONN_VAR(var.name, listLength(box), memberName(var.name, Connector.name(conn))) :: potentials[v];
              end if;
            end for;
          end for;
          c := ComponentRef.rest(c);
        end while;
      end if;
    end for;
  end connectorVariables;

  function applyConnSubs
    "the variable of a connector subscripted with the indices of the connector,
     the dimensions of the variable inside the connector stay whole"
    input ComponentRef cr;
    input Integer connDims;
    input list<Subscript> indices;
    output Expression outExp;
  protected
    list<Subscript> subs;
  algorithm
    outExp := Expression.fromCref(cr);
    if Type.isArray(Expression.typeOf(outExp)) and connDims > 0 then
      subs := List.firstN(indices, intMin(connDims, Type.dimensionCount(Expression.typeOf(outExp))));
      outExp := Expression.applySubscripts(subs, outExp);
    end if;
  end applyConnSubs;

  function makeEqualityAssert
    "assert(abs(l - r) <= 0) for Reals, assert(l == r) else"
    input Expression l;
    input Expression r;
    input Type ty;
    output Equation eq;
  protected
    Type elem_ty = Type.arrayElementType(ty);
    Expression exp;
  algorithm
    if Type.isArray(ty) then
      Error.addInternalError(getInstanceName() + ": connected parameters of array type are not supported with --resizableArrays yet: "
        + Expression.toString(l) + ", " + Expression.toString(r), sourceInfo());
      fail();
    end if;
    if Type.isReal(elem_ty) then
      exp := Expression.BINARY(l, Operator.makeSub(elem_ty), r);
      exp := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.ABS_REAL, {exp}, Expression.variability(exp), Purity.PURE));
      exp := Expression.RELATION(exp, Operator.makeLessEq(elem_ty), Expression.REAL(0.0), -1);
    else
      exp := Expression.RELATION(l, Operator.makeEqual(elem_ty), r, -1);
    end if;
    eq := Equation.ASSERT(exp, Expression.STRING("Connected constants/parameters must be equal"),
      NFBuiltin.ASSERTIONLEVEL_ERROR, NFInstNode.NO_SCOPE, DAE.emptyElementSource);
  end makeEqualityAssert;

  function wrapLoops
    "the equations in for loops, the first loop outermost"
    input list<Equation> body;
    input list<tuple<InstNode, Expression>> loops;
    output list<Equation> eqs = body;
  algorithm
    if listEmpty(body) then
      return;
    end if;
    for l in listReverse(loops) loop
      eqs := {Equation.FOR(Util.tuple21(l), SOME(Util.tuple22(l)), eqs, NFInstNode.NO_SCOPE, DAE.emptyElementSource)};
    end for;
  end wrapLoops;

  function iterExp
    input InstNode iter;
    output Expression exp = Expression.fromCref(ComponentRef.makeIterator(iter, Type.INTEGER()));
  end iterExp;

  function rangeExp
    input Sym lo;
    input Sym hi;
    input UnorderedMap<String, Expression> params;
    output Expression exp = Expression.makeRange(symToExp(lo, params), NONE(), symToExp(hi, params));
  end rangeExp;

  function generateEquations
    input Sets sets;
    input Vector<Vertex> vertices;
    input array<list<ConnVar>> potentials;
    input array<list<ConnVar>> flows;
    input array<list<ConnVar>> streams;
    input UnorderedMap<String, Expression> params;
    input UnorderedMap<String, Variable> variables;
    input list<Aff> facts;
    input UnorderedSet<String> fixed "size parameters that keep their values";
    output list<Equation> equations = {};
  protected
    Integer n = Vector.size(sets.pieceVertex);
    array<list<Integer>> groups = arrayCreate(n, {});
    Integer r;
  algorithm
    for p in n:-1:1 loop
      r := pieceFind(sets, p);
      groups[r] := p :: groups[r];
    end for;
    for p in 1:n loop
      // sets of pieces that are always empty with the fixed sizes have no equations
      if not listEmpty(groups[p]) and not List.any(groups[p], function fixedEmpty(sets = sets, fixed = fixed, params = params)) then
        equations := setEquations(groups[p], sets, vertices, potentials, flows, streams, params, variables, facts, equations);
      end if;
    end for;
    equations := listReverseInPlace(equations);
  end generateEquations;

  function setEquations
    input list<Integer> members;
    input Sets sets;
    input Vector<Vertex> vertices;
    input array<list<ConnVar>> potentials;
    input array<list<ConnVar>> flows;
    input array<list<ConnVar>> streams;
    input UnorderedMap<String, Expression> params;
    input UnorderedMap<String, Variable> variables;
    input list<Aff> facts;
    input output list<Equation> equations;
  protected
    UnorderedMap<Integer, ClassNodes> cls "class -> (piece, dim, off)";
    Boolean stream_eqs "one inside and one outside connector: their stream variables are equal";
    list<Integer> sreal "the members with stream variables, without inside connectors without flow";
    Integer n_outside;
    Connector conn;
    list<Integer> cls_order = {}, free = {}, real = {}, refs, nonempty;
    UnorderedSet<Integer> nonempty_set;
    Boolean collapsed, elementwise;
    Integer c, cnt, ref, v, d;
    Sym off, lo, hi;
    Box box;
    list<tuple<Integer, Integer, Sym>> nodes;
    UnorderedMap<Integer, Sym> tlo, thi "the range of a free class";
    UnorderedMap<Integer, Expression> tval "the iterator (or constant) of a free class";
    list<tuple<InstNode, Expression>> loops = {}, ploops;
    UnorderedMap<Integer, InstNode> loop_iters "loop dimension -> its iterator";
    UnorderedMap<Integer, IdxList> idx;
    list<Idx> pidx, ridx;
    list<Subscript> pexps, rexps;
    InstNode iter;
    Expression e;
    list<Equation> body;
    Option<Sym> trange_lo, trange_hi;
  algorithm
    (cls, free) := setFreeClasses(members, sets, facts);

    // the members that may be non-empty
    nonempty := list(p for p guard boxEmpty(Vector.get(sets.pieceBox, p), facts) <> YES in members);
    if listEmpty(nonempty) then
      return;
    end if;
    nonempty_set := UnorderedSet.fromList(nonempty, Util.id, intEq);

    // the ranges of the free classes are the same for all nonempty
    tlo := UnorderedMap.new<Sym>(Util.id, intEq);
    thi := UnorderedMap.new<Sym>(Util.id, intEq);
    tval := UnorderedMap.new<Expression>(Util.id, intEq);
    for c in free loop
      for nd in UnorderedMap.getOrFail(c, cls) loop
        (ref, d, off) := nd;
        if UnorderedSet.contains(ref, nonempty_set) then
          box := Vector.get(sets.pieceBox, ref);
          lo := symAdd(ivLo(listGet(box, d)), off, facts);
          hi := symAdd(ivHi(listGet(box, d)), off, facts);
          if UnorderedMap.contains(c, tlo) then
            if not (symEq(lo, UnorderedMap.getOrFail(c, tlo)) and symEq(hi, UnorderedMap.getOrFail(c, thi))) then
              Error.addInternalError(getInstanceName() + ": --resizableArrays: different ranges in one connection set: " +
                setString(nonempty, sets, vertices), sourceInfo());
              fail();
            end if;
          else
            UnorderedMap.add(c, lo, tlo);
            UnorderedMap.add(c, hi, thi);
          end if;
        end if;
      end for;
      lo := UnorderedMap.getOrFail(c, tlo);
      hi := UnorderedMap.getOrFail(c, thi);
      if symEq(lo, hi) then
        UnorderedMap.add(c, symToExp(lo, params), tval);
      else
        iter := InstNode.newUniqueIterator();
        loops := (iter, rangeExp(lo, hi, params)) :: loops;
        UnorderedMap.add(c, iterExp(iter), tval);
      end if;
    end for;
    loops := listReverseInPlace(loops);

    // the indices of the nonempty
    idx := UnorderedMap.new<IdxList>(Util.id, intEq);
    for p in nonempty loop
      box := Vector.get(sets.pieceBox, p);
      pidx := {};
      for d in 1:listLength(box) loop
        (c, off) := dimFind(sets, dimNode(sets, p, d), facts);
        if UnorderedMap.contains(c, tval) then
          // t - off
          e := Expression.BINARY(UnorderedMap.getOrFail(c, tval), Operator.makeSub(Type.INTEGER()), symToExp(off, params));
          pidx := IDX_EXP(SimplifyExp.simplify(e)) :: pidx;
        elseif symEq(ivLo(listGet(box, d)), ivHi(listGet(box, d))) then
          pidx := IDX_EXP(symToExp(ivLo(listGet(box, d)), params)) :: pidx;
        else
          pidx := IDX_LOOP(d) :: pidx;
        end if;
      end for;
      UnorderedMap.add(p, listReverseInPlace(pidx), idx);
    end for;

    real := list(p for p guard isSome(vertexConn(vertices, Vector.get(sets.pieceVertex, p))) in nonempty);
    if listEmpty(real) then
      return;
    end if;

    sreal := if listLength(real) > 2 then
      list(p for p guard not isNoFlowInside(Vector.get(sets.pieceVertex, p), vertices, flows, variables) in real) else real;

    // the reference member: no loops, else certainly non-empty with one loop;
    // a member with stream variables first
    refs := list(p for p guard listEmpty(loopDims(UnorderedMap.getOrFail(p, idx))) in real);
    if listEmpty(refs) then
      refs := list(p for p guard boxEmpty(Vector.get(sets.pieceBox, p), facts) == NO and
        listLength(loopDims(UnorderedMap.getOrFail(p, idx))) == 1 in real);
    end if;
    refs := listAppend(list(p for p guard List.contains(sreal, p, intEq) in refs),
                       list(p for p guard not List.contains(sreal, p, intEq) in refs));
    if listEmpty(refs) then
      Error.addInternalError(getInstanceName() + ": --resizableArrays: no reference element in the connection set " +
        setString(nonempty, sets, vertices), sourceInfo());
      fail();
    end if;
    ref := listHead(refs);
    box := Vector.get(sets.pieceBox, ref);
    ridx := UnorderedMap.getOrFail(ref, idx);

    // stream variables of outside connectors
    n_outside := 0;
    for p in sreal loop
      SOME(conn) := vertexConn(vertices, Vector.get(sets.pieceVertex, p));
      if Connector.isOutside(conn) then
        n_outside := n_outside + 1;
      end if;
    end for;
    stream_eqs := n_outside == 1 and listLength(sreal) == 2 and List.contains(sreal, ref, intEq);
    if n_outside > 0 and listLength(sreal) > 1 and not stream_eqs and List.any(list(not listEmpty(streams[Vector.get(sets.pieceVertex, p)]) for p in sreal), Util.id) then
      unsupported("stream variables in the connection set " + setString(nonempty, sets, vertices) +
        " (only one inside and one outside connector)", DAE.emptyElementSource);
    end if;
    rexps := list(Subscript.INDEX(idxValue(i, box, NONE(), params)) for i in ridx);

    // potential equations: every member equal to the reference
    for p in real loop
      v := Vector.get(sets.pieceVertex, p);
      box := Vector.get(sets.pieceBox, p);
      pidx := UnorderedMap.getOrFail(p, idx);
      ploops := {};
      loop_iters := UnorderedMap.new<InstNode>(Util.id, intEq);
      for d in loopDims(pidx) loop
        iter := InstNode.newUniqueIterator();
        UnorderedMap.add(d, iter, loop_iters);
        lo := ivLo(listGet(box, d));
        if p == ref then
          lo := symAddInt(lo, 1, facts);
        end if;
        ploops := (iter, rangeExp(lo, ivHi(listGet(box, d)), params)) :: ploops;
      end for;
      ploops := listReverseInPlace(ploops);
      if p == ref and listEmpty(ploops) then
        continue;
      end if;
      pexps := list(Subscript.INDEX(idxValue(i, box, SOME(loop_iters), params)) for i in pidx);
      body := potentialEquations(potentials[v], potentials[Vector.get(sets.pieceVertex, ref)], pexps, rexps);
      if stream_eqs and List.contains(sreal, p, intEq) then
        body := listAppend(potentialEquations(streams[v], streams[Vector.get(sets.pieceVertex, ref)], pexps, rexps), body);
      end if;
      equations := List.append_reverse(wrapLoops(wrapLoops(body, ploops), loops), equations);
    end for;

    // the flow equation: the sum over all nonempty, the loop dimensions summed
    elementwise := List.any(list(not listEmpty(loopDims(UnorderedMap.getOrFail(p, idx))) for p in real), Util.id);
    body := flowEquations(real, sets, vertices, flows, idx, elementwise, params);
    equations := List.append_reverse(wrapLoops(body, loops), equations);
  end setEquations;

  function isNoFlowInside
    "an inside connector whose flow variables can not be positive (min >= 0 or
     bound to 0), like NFConnectEquations.isNoFlowInside: no member of the
     stream equations"
    input Integer v;
    input Vector<Vertex> vertices;
    input array<list<ConnVar>> flows;
    input UnorderedMap<String, Variable> variables;
    output Boolean noFlow;
  protected
    Connector conn;
    Variable var;
    Option<Expression> oe;
  algorithm
    noFlow := match vertexConn(vertices, v)
      case SOME(conn) then Connector.isInside(conn) and not listEmpty(flows[v]);
      else false;
    end match;
    for cv in flows[v] loop
      if not noFlow then
        break;
      end if;
      noFlow := match UnorderedMap.get(ComponentRef.toString(ComponentRef.stripSubscriptsAll(cv.cref)), variables)
        case SOME(var)
          algorithm
            oe := Binding.typedExp(Variable.lookupTypeAttribute("min", var));
            if isSome(oe) then
              oe := Expression.uniformArrayElement(Util.getOption(oe));
              noFlow := Util.applyOptionOrDefault(oe, Expression.isNonNegative, false);
            else
              oe := Binding.getExpOpt(var.binding);
              if isSome(oe) then
                oe := Expression.uniformArrayElement(Util.getOption(oe));
              end if;
              noFlow := Util.applyOptionOrDefault(oe, Expression.isZero, false);
            end if;
          then noFlow;
        else false;
      end match;
    end for;
  end isNoFlowInside;

  function prependNode
    input Option<list<tuple<Integer, Integer, Sym>>> old;
    input tuple<Integer, Integer, Sym> node;
    output list<tuple<Integer, Integer, Sym>> res;
  algorithm
    res := match old
      local list<tuple<Integer, Integer, Sym>> l;
      case SOME(l) then node :: l;
      else {node};
    end match;
  end prependNode;

  function setFreeClasses
    "the dimension classes of the members of a set (class -> its nodes: piece,
     dimension, offset) and the free ones, in the order of the members: no
     collapsed node, every member exactly once"
    input list<Integer> members;
    input Sets sets;
    input list<Aff> facts;
    output UnorderedMap<Integer, ClassNodes> cls;
    output list<Integer> free = {};
  protected
    list<Integer> cls_order = {};
    Integer c;
    Sym off;
    Boolean collapsed;
    UnorderedMap<Integer, Integer> counts;
  algorithm
    cls := UnorderedMap.new<ClassNodes>(Util.id, intEq);
    for p in members loop
      for d in 1:listLength(Vector.get(sets.pieceBox, p)) loop
        (c, off) := dimFind(sets, dimNode(sets, p, d), facts);
        if not UnorderedMap.contains(c, cls) then
          cls_order := c :: cls_order;
        end if;
        UnorderedMap.addUpdate(c, function prependNode(node = (p, d, off)), cls);
      end for;
    end for;
    for c in listReverse(cls_order) loop
      collapsed := false;
      counts := UnorderedMap.new<Integer>(Util.id, intEq);
      for nd in UnorderedMap.getOrFail(c, cls) loop
        if Vector.get(sets.collapsed, dimNode(sets, Util.tuple31(nd), Util.tuple32(nd))) then
          collapsed := true;
        end if;
        UnorderedMap.addUpdate(Util.tuple31(nd), function incCount(dummy = 0), counts);
      end for;
      if UnorderedMap.size(counts) <> listLength(members) or
         List.any(list(n <> 1 for n in UnorderedMap.valueList(counts)), Util.id) then
        collapsed := true;
      end if;
      if not collapsed then
        free := c :: free;
      end if;
    end for;
    free := listReverseInPlace(free);
  end setFreeClasses;

  function incCount
    input Option<Integer> old;
    input Integer dummy;
    output Integer n = Util.getOptionOrDefault(old, 0) + 1;
  end incCount;

  function vertexConn
    input Vector<Vertex> vertices;
    input Integer v;
    output Option<Connector> conn;
  algorithm
    VERTEX(conn = conn) := Vector.get(vertices, v);
  end vertexConn;

  type ClassNodes = list<tuple<Integer, Integer, Sym>> "the nodes of a dimension class: piece, dimension, offset";
  type IdxList = list<Idx>;

  function loopDims
    input list<Idx> idx;
    output list<Integer> dims = {};
  algorithm
    for i in listReverse(idx) loop
      _ := match i
        case IDX_LOOP() algorithm dims := i.dim :: dims; then ();
        else ();
      end match;
    end for;
  end loopDims;

  function idxValue
    "the index expression of a dimension: loops get their iterators in order,
     without loops the first element"
    input Idx i;
    input Box box;
    input Option<UnorderedMap<Integer, InstNode>> loopIters "the iterators of the loop dimensions, NONE for the first element";
    input UnorderedMap<String, Expression> params;
    output Expression exp;
  algorithm
    exp := match (i, loopIters)
      local
        UnorderedMap<Integer, InstNode> iters;
      case (IDX_EXP(), _) then i.exp;
      case (IDX_LOOP(), NONE()) then symToExp(ivLo(listGet(box, i.dim)), params);
      case (IDX_LOOP(), SOME(iters)) then iterExp(UnorderedMap.getOrFail(i.dim, iters));
    end match;
  end idxValue;

  function potentialEquations
    input list<ConnVar> vars1;
    input list<ConnVar> vars2;
    input list<Subscript> inds1;
    input list<Subscript> inds2;
    output list<Equation> equations = {};
  protected
    Expression l, r;
    Type ty;
  algorithm
    for v1 in vars1 loop
      for v2 in vars2 loop
        if v1.member == v2.member and
           Type.isEqual(Type.arrayElementType(ComponentRef.nodeType(v1.cref)), Type.arrayElementType(ComponentRef.nodeType(v2.cref))) then
          l := applyConnSubs(v1.cref, v1.connDims, inds1);
          r := applyConnSubs(v2.cref, v2.connDims, inds2);
          ty := Expression.typeOf(l);
          if ComponentRef.variability(v1.cref) > Variability.NON_STRUCTURAL_PARAMETER and ComponentRef.variability(v2.cref) > Variability.NON_STRUCTURAL_PARAMETER then
            equations := Equation.makeEquality(l, r, ty, scalarizeMode = NFEquation.ScalarizeMode.DONT_SCALARIZE) :: equations;
          else
            equations := makeEqualityAssert(l, r, ty) :: equations;
          end if;
        end if;
      end for;
    end for;
    equations := listReverseInPlace(equations);
  end potentialEquations;

  function flowEquations
    input list<Integer> members;
    input Sets sets;
    input Vector<Vertex> vertices;
    input array<list<ConnVar>> flows;
    input UnorderedMap<Integer, IdxList> idx;
    input Boolean elementwise;
    input UnorderedMap<String, Expression> params;
    output list<Equation> equations = {};
  protected
    UnorderedMap<String, ExpList> terms = UnorderedMap.new<ExpList>(stringHashDjb2, stringEq) "the terms of each sum, in reverse order";
    Integer v, sz;
    Box box;
    list<Idx> pidx;
    list<Subscript> inds;
    Box vbox;
    Boolean is_sum, outside, all_outside;
    Connector conn;
    Expression e, sum_exp;
    list<Expression> expl;
    Type ty;
    list<Dimension> mdims;
  algorithm
    // the outside connectors are subtracted, if all are outside nothing is
    all_outside := true;
    for p in members loop
      SOME(conn) := vertexConn(vertices, Vector.get(sets.pieceVertex, p));
      if not Connector.isOutside(conn) then
        all_outside := false;
      end if;
    end for;
    for p in members loop
      v := Vector.get(sets.pieceVertex, p);
      SOME(conn) := vertexConn(vertices, v);
      outside := Connector.isOutside(conn) and not all_outside;
      box := Vector.get(sets.pieceBox, p);
      pidx := UnorderedMap.getOrFail(p, idx);
      is_sum := not listEmpty(loopDims(pidx));
      vbox := vertexBox(vertices, v);
      inds := list(flowSubscript(i, box, vbox, params) for i in pidx);
      for fv in flows[v] loop
        mdims := Type.arrayDims(ComponentRef.nodeType(fv.cref));
        if elementwise and not listEmpty(mdims) then
          if listLength(mdims) <> 1 or not Dimension.isKnown(listHead(mdims)) then
            Error.addInternalError(getInstanceName() + ": the flow variable " + ComponentRef.toString(fv.cref) +
              " has to be a vector of known size inside its connector to sum it over a range of connectors.", sourceInfo());
            fail();
          end if;
          sz := Dimension.size(listHead(mdims));
          for k in 1:sz loop
            e := flowTerm(ComponentRef.setSubscripts({Subscript.INDEX(Expression.INTEGER(k))}, fv.cref), fv.connDims, inds, is_sum, outside);
            addNamed(fv.member + "[" + intString(k) + "]", e, terms);
          end for;
        else
          e := flowTerm(fv.cref, fv.connDims, inds, is_sum, outside);
          addNamed(fv.member, e, terms);
        end if;
      end for;
    end for;

    // one sum for each flow variable, in the order of their first terms
    for name in UnorderedMap.keyList(terms) loop
      expl := listReverse(UnorderedMap.getOrFail(name, terms));
      sum_exp :: expl := expl;
      for e in expl loop
        sum_exp := Expression.BINARY(sum_exp, Operator.makeAdd(Expression.typeOf(e)), e);
      end for;
      ty := Expression.typeOf(sum_exp);
      equations := Equation.makeEquality(sum_exp, Expression.makeZero(ty), ty) :: equations;
    end for;
    equations := listReverseInPlace(equations);
  end flowEquations;

  function flowSubscript
    "an index or a slice of the summed elements (no : for whole dimensions, the
     backend needs the ranges of resizable dimensions)"
    input Idx i;
    input Box box;
    input Box vertexBox;
    input UnorderedMap<String, Expression> params;
    output Subscript sub;
  protected
    Iv iv, viv;
  algorithm
    sub := match i
      case IDX_EXP() then Subscript.INDEX(i.exp);
      case IDX_LOOP()
        algorithm
          iv := listGet(box, i.dim);
          viv := listGet(vertexBox, i.dim);
        then Subscript.SLICE(rangeExp(ivLo(iv), ivHi(iv), params));
    end match;
  end flowSubscript;

  function flowTerm
    input ComponentRef cr;
    input Integer connDims;
    input list<Subscript> inds;
    input Boolean isSum;
    input Boolean outside;
    output Expression e;
  algorithm
    e := applyConnSubs(cr, connDims, inds);
    if isSum then
      // the sum over all elements of the summed dimensions
      e := Expression.CALL(Call.makeTypedCall(NFBuiltinFuncs.SUM,
        {e}, Expression.variability(e), Purity.PURE, Type.arrayElementType(Expression.typeOf(e))));
    end if;
    if outside then
      e := Expression.negate(e);
    end if;
  end flowTerm;

  type ExpList = list<Expression>;

  function addNamed
    "adds a term to the sum of the flow variable name"
    input String name;
    input Expression e;
    input UnorderedMap<String, ExpList> terms;
  algorithm
    UnorderedMap.addUpdate(name, function prependTerm(e = e), terms);
  end addNamed;

  function prependTerm
    input Option<list<Expression>> old;
    input Expression e;
    output list<Expression> res = e :: Util.getOptionOrDefault(old, {});
  end prependTerm;

  function setString
    input list<Integer> members;
    input Sets sets;
    input Vector<Vertex> vertices;
    output String str = stringDelimitList(list(vertexName(vertices, Vector.get(sets.pieceVertex, p)) +
      boxString(Vector.get(sets.pieceBox, p)) for p in members), ", ");
  end setString;

  function dumpSets
    input Sets sets;
    input Vector<Vertex> vertices;
    input list<Aff> facts;
  protected
    Integer n = Vector.size(sets.pieceVertex);
    array<list<Integer>> groups = arrayCreate(n, {});
    Integer r;
  algorithm
    print("Resizable connection sets (facts: " + stringDelimitList(list(affString(f) + " >= 0" for f in facts), ", ") + "):\n");
    for p in n:-1:1 loop
      r := pieceFind(sets, p);
      groups[r] := p :: groups[r];
    end for;
    for p in 1:n loop
      if not listEmpty(groups[p]) then
        print("  {" + setString(groups[p], sets, vertices) + "}\n");
      end if;
    end for;
  end dumpSets;

  // ---------------------------------------------------------------------------
  // the overconstrained connection graph with symbolic sizes
  //
  // Like NFOCConnectionGraph, but on the symbolic connection sets instead of
  // the elements: G1 is the graph of the connections of the overconstrained
  // connectors (redundant connections are ignored), G2 adds the branches. G2 is
  // a forest (no broken connections) iff  components(G1) - branches =
  // components(G2), checked as an identity of polynomials in the size
  // parameters. Every component of G2 gets its definite root, or the potential
  // root of the smallest priority (both have to be unique). Everything else
  // (rooted, uniqueRoot, broken connections, ...) is not supported: the caller
  // uses the classic graph then.
  // ---------------------------------------------------------------------------

  uniontype Poly
    "a polynomial in the size parameters"
    record POLY
      list<tuple<String, Integer>> terms "monomial (names joined by *, sorted) -> coefficient, sorted, no zeros";
    end POLY;
  end Poly;

  function polyConst
    input Integer c;
    output Poly p = POLY(if c == 0 then {} else {("", c)});
  end polyConst;

  function polyFromAff
    input Aff a;
    output Poly p;
  protected
    Integer c;
    list<tuple<String, Integer>> k;
  algorithm
    AFF(c, k) := a;
    p := polyNormalize((if c == 0 then {} else {("", c)}) :: {k});
  end polyFromAff;

  function polyNormalize
    "the sum of lists of terms"
    input list<list<tuple<String, Integer>>> termLists;
    output Poly p;
  protected
    UnorderedMap<String, Integer> acc = UnorderedMap.new<Integer>(stringHashDjb2, stringEq);
    String m;
    Integer c;
  algorithm
    for l in termLists loop
      for t in l loop
        (m, c) := t;
        UnorderedMap.addUpdate(m, function addInt(c = c), acc);
      end for;
    end for;
    p := POLY(list((m, UnorderedMap.getOrFail(m, acc)) for m guard UnorderedMap.getOrFail(m, acc) <> 0
      in List.sort(UnorderedMap.keyList(acc), stringGreater)));
  end polyNormalize;

  function addInt
    input Option<Integer> old;
    input Integer c;
    output Integer n = Util.getOptionOrDefault(old, 0) + c;
  end addInt;

  function polyAdd
    input Poly a;
    input Poly b;
    output Poly p = polyNormalize({a.terms, b.terms});
  end polyAdd;

  function polySub
    input Poly a;
    input Poly b;
    output Poly p = polyNormalize({a.terms, list((Util.tuple21(t), -Util.tuple22(t)) for t in b.terms)});
  end polySub;

  function polyMul
    input Poly a;
    input Poly b;
    output Poly p;
  protected
    list<tuple<String, Integer>> terms = {};
  algorithm
    for ta in a.terms loop
      for tb in b.terms loop
        terms := (monomialMul(Util.tuple21(ta), Util.tuple21(tb)), Util.tuple22(ta) * Util.tuple22(tb)) :: terms;
      end for;
    end for;
    p := polyNormalize({terms});
  end polyMul;

  function monomialMul
    input String m1;
    input String m2;
    output String m;
  protected
    list<String> n1 = {}, n2 = {};
  algorithm
    if m1 <> "" then
      n1 := Util.stringSplitAtChar(m1, "*");
    end if;
    if m2 <> "" then
      n2 := Util.stringSplitAtChar(m2, "*");
    end if;
    m := stringDelimitList(List.sort(listAppend(n1, n2), stringGreater), "*");
  end monomialMul;

  function polyString
    input Poly p;
    output String str = if listEmpty(p.terms) then "0" else
      stringDelimitList(list(intString(Util.tuple22(t)) + (if Util.tuple21(t) == "" then "" else "*" + Util.tuple21(t)) for t in p.terms), " + ");
  end polyString;

  function polyEq
    input Poly a;
    input Poly b;
    output Boolean eq = polyString(a) == polyString(b);
  end polyEq;

  function ocUnsupported
    "the symbolic overconstrained graph does not support this, the classic one is used"
    input String msg;
  algorithm
    if Flags.isSet(Flags.CGRAPH) then
      print("NFResizableConnections: symbolic overconstrained connection graph not used: " + msg + "\n");
    end if;
    fail();
  end ocUnsupported;

  function symLength
    "the number of elements of lo:hi as polynomial, lo:hi certainly not empty"
    input Sym lo;
    input Sym hi;
    input list<Aff> facts;
    output Poly p;
  protected
    Sym d = symSub(hi, lo, facts);
  algorithm
    if not symIsAff(d) or symLe(lo, hi, facts) <> YES then
      ocUnsupported("the size of " + symString(lo) + ":" + symString(hi) + " is not polynomial");
    end if;
    p := polyFromAff(affAdd(symGetAff(d), affInt(1)));
  end symLength;

  function boxCount
    input Box box;
    input list<Aff> facts;
    output Poly p = polyConst(1);
  algorithm
    for iv in box loop
      p := polyMul(p, symLength(ivLo(iv), ivHi(iv), facts));
    end for;
  end boxCount;

  function setGroups
    "the members of each set"
    input Sets sets;
    output list<list<Integer>> groups = {};
  protected
    Integer n = Vector.size(sets.pieceVertex);
    array<list<Integer>> g = arrayCreate(n, {});
    Integer r;
  algorithm
    for p in n:-1:1 loop
      r := pieceFind(sets, p);
      arrayUpdate(g, r, p :: g[r]);
    end for;
    for p in n:-1:1 loop
      if not listEmpty(g[p]) then
        groups := g[p] :: groups;
      end if;
    end for;
  end setGroups;

  function setComponents
    "the number of components of a set: the product of the sizes of its free
     classes; NONE for a set of virtual hubs only"
    input list<Integer> members;
    input Sets sets;
    input Vector<Vertex> vertices;
    input list<Aff> facts;
    output Option<Poly> count;
  protected
    UnorderedMap<Integer, ClassNodes> cls;
    list<Integer> free;
    Integer p, d;
    Sym off, lo, hi;
    Box box;
    Poly c;
  algorithm
    for m in members loop
      if boxEmpty(Vector.get(sets.pieceBox, m), facts) <> NO then
        ocUnsupported("a piece of " + vertexName(vertices, Vector.get(sets.pieceVertex, m)) + " may be empty");
      end if;
    end for;
    if not List.any(list(isSome(vertexConn(vertices, Vector.get(sets.pieceVertex, m))) for m in members), Util.id) then
      count := NONE();
      return;
    end if;
    (cls, free) := setFreeClasses(members, sets, facts);
    c := polyConst(1);
    for fc in free loop
      (p, d, off) := listHead(UnorderedMap.getOrFail(fc, cls));
      box := Vector.get(sets.pieceBox, p);
      lo := symAdd(ivLo(listGet(box, d)), off, facts);
      hi := symAdd(ivHi(listGet(box, d)), off, facts);
      for nd in UnorderedMap.getOrFail(fc, cls) loop
        (p, d, off) := nd;
        box := Vector.get(sets.pieceBox, p);
        if not (symEq(symAdd(ivLo(listGet(box, d)), off, facts), lo) and symEq(symAdd(ivHi(listGet(box, d)), off, facts), hi)) then
          ocUnsupported("different ranges in one set");
        end if;
      end for;
      c := polyMul(c, symLength(lo, hi, facts));
    end for;
    count := SOME(c);
  end setComponents;

  function componentCount
    input Sets sets;
    input Vector<Vertex> vertices;
    input list<Aff> facts;
    output Poly count = polyConst(0);
  protected
    Option<Poly> oc;
    Poly c;
  algorithm
    for members in setGroups(sets) loop
      oc := setComponents(members, sets, vertices, facts);
      if isSome(oc) then
        SOME(c) := oc;
        count := polyAdd(count, c);
      end if;
    end for;
  end componentCount;

  uniontype OcRoot
    "a Connections.root (priority -1) or potentialRoot call: the elements of a connector"
    record OC_ROOT
      Integer vertex;
      Box elements;
      Integer priority;
    end OC_ROOT;
  end OcRoot;

  uniontype OcGraph
    record OC_GRAPH
      UnorderedMap<String, String> members "connector -> its overconstrained member";
      UnorderedSet<String> prefixes "the prefixes of the overconstrained connectors";
      list<Edge> connections;
      list<Edge> branches;
      list<OcRoot> roots;
      list<tuple<Integer, Box>> boxes "the elements of roots and isRoot arguments";
    end OC_GRAPH;
  end OcGraph;

  function ocMembers
    "the connectors with an overconstrained member (e.g. terminal for terminal.theta)"
    input list<Variable> variables;
    output UnorderedMap<String, String> members = UnorderedMap.new<String>(stringHashDjb2, stringEq);
    output UnorderedSet<String> prefixes = UnorderedSet.new(stringHashDjb2, stringEq);
  protected
    ComponentRef c, conn;
    String key, name;
    Option<String> old;
  algorithm
    for var in variables loop
      c := var.name;
      while not ComponentRef.isEmpty(c) loop
        if InstNode.isComponent(ComponentRef.node(c)) and
           Class.isOverdetermined(InstNode.getClass(ComponentRef.node(c))) then
          conn := ComponentRef.rest(c);
          if not ComponentRef.isEmpty(conn) then
            key := ComponentRef.toString(ComponentRef.stripSubscriptsAll(conn));
            name := ComponentRef.firstName(c);
            old := UnorderedMap.get(key, members);
            if isSome(old) and Util.getOption(old) <> name then
              ocUnsupported("the connector " + key + " has several overconstrained members");
            end if;
            UnorderedMap.add(key, name, members);
            while not ComponentRef.isEmpty(conn) loop
              UnorderedSet.add(ComponentRef.toString(ComponentRef.stripSubscriptsAll(conn)), prefixes);
              conn := ComponentRef.rest(conn);
            end while;
          end if;
          break;
        end if;
        c := ComponentRef.rest(c);
      end while;
    end for;
  end ocMembers;

  function connectorKey
    input Expression exp;
    output String key = ComponentRef.toString(ComponentRef.stripSubscriptsAll(Expression.toCref(exp)));
  end connectorKey;

  function ocConnector
    "the connector of an overconstrained member, e.g. a[i].terminal for a[i].terminal.theta"
    input Expression arg;
    input OcGraph g;
    output Expression conn;
  protected
    ComponentRef cr = Expression.toCref(arg), rest;
    String key;
  algorithm
    rest := ComponentRef.rest(cr);
    key := if ComponentRef.isEmpty(rest) then "" else ComponentRef.toString(ComponentRef.stripSubscriptsAll(rest));
    if key == "" or not UnorderedMap.contains(key, g.members) or
       UnorderedMap.getOrFail(key, g.members) <> ComponentRef.firstName(cr) or
       not listEmpty(ComponentRef.getSubscripts(cr)) then
      ocUnsupported("the argument " + Expression.toString(arg) + " of a Connections operator");
    end if;
    conn := Expression.fromCref(rest);
  end ocConnector;

  function sideElements
    "the vertex and the elements of a connector (array) in the domain of the
     surrounding loops, every slice an own dimension"
    input Expression conn;
    input list<String> iterNames;
    input Box dom;
    input DAE.ElementSource source;
    input Context ctx;
    output Integer v;
    output Box elements;
  protected
    list<SubEntry> entries;
    list<Integer> iters;
    list<Sym> offs;
    Box d, slice_ivs = {};
    list<Aff> facts = {};
  algorithm
    (v, entries) := connectSide(conn, iterNames, source, ctx);
    for e in entries loop
      if isSliced(e) then
        slice_ivs := IV(symInt(1), symAddInt(symSub(sliceHi(e), sliceLo(e), facts), 1, facts)) :: slice_ivs;
      end if;
    end for;
    d := listAppend(dom, listReverse(slice_ivs));
    (iters, offs) := sideDims(entries, listLength(dom), facts);
    elements := sideImage(SIDE(v, iters, offs), d, facts);
  end sideElements;

  type OcOp = enumeration(BRANCH, ROOT, POTENTIAL_ROOT, IS_ROOT, OTHER, NOT_OPERATOR)
    "the Connections operators (OTHER: rooted, uniqueRoot, uniqueRootIndices)";

  function connectionsOperator
    input Expression exp;
    output OcOp op;
  algorithm
    op := match exp
      local Function fn;
      case Expression.CALL(call = Call.TYPED_CALL(fn = fn))
        then match AbsynUtil.pathString(Function.name(fn))
          case "Connections.branch" then OcOp.BRANCH;
          case "Connections.root" then OcOp.ROOT;
          case "Connections.potentialRoot" then OcOp.POTENTIAL_ROOT;
          case "Connections.isRoot" then OcOp.IS_ROOT;
          case "Connections.rooted" then OcOp.OTHER;
          case "rooted" then OcOp.OTHER;
          case "Connections.uniqueRoot" then OcOp.OTHER;
          case "Connections.uniqueRootIndices" then OcOp.OTHER;
          else OcOp.NOT_OPERATOR;
        end match;
      else OcOp.NOT_OPERATOR;
    end match;
  end connectionsOperator;

  function callArgs
    input Expression exp;
    output list<Expression> args;
  algorithm
    Expression.CALL(call = Call.TYPED_CALL(arguments = args)) := exp;
  end callArgs;

  function collectOc
    "the connections of overconstrained connectors, the branches, roots and the
     elements of the isRoot arguments"
    input Equation eq;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input output OcGraph g;
  protected
    Sym lo, hi;
    Integer v;
    Box elements;
    list<Expression> args;
    Integer prio;
  algorithm
    () := match eq
      local
        Expression range, e;
      case Equation.CONNECT()
        algorithm
          if UnorderedMap.contains(connectorKey(eq.lhs), g.members) and UnorderedMap.contains(connectorKey(eq.rhs), g.members) then
            g.connections := makeEdge(eq.lhs, eq.rhs, iterNames, dom, eq.source, ctx) :: g.connections;
          elseif UnorderedSet.contains(connectorKey(eq.lhs), g.prefixes) or UnorderedSet.contains(connectorKey(eq.rhs), g.prefixes) then
            ocUnsupported("a connection of connectors that contain overconstrained connectors");
          end if;
        then ();

      case Equation.FOR(range = SOME(range as Expression.RANGE()))
        algorithm
          checkStep(range.step, eq.source);
          lo := expToSym(range.start, ctx, eq.source);
          hi := expToSym(range.stop, ctx, eq.source);
          for b in eq.body loop
            g := collectOc(b, listAppend(iterNames, {InstNode.name(eq.iterator)}), listAppend(dom, {IV(lo, hi)}), ctx, g);
          end for;
        then ();

      case Equation.NORETCALL(exp = e)
        algorithm
          () := match connectionsOperator(e)
            case OcOp.BRANCH
              algorithm
                args := callArgs(e);
                g.branches := makeEdge(ocConnector(listHead(args), g), ocConnector(listGet(args, 2), g),
                  iterNames, dom, eq.source, ctx) :: g.branches;
              then ();
            case OcOp.ROOT
              algorithm
                (v, elements) := sideElements(ocConnector(listHead(callArgs(e)), g), iterNames, dom, eq.source, ctx);
                g.roots := OC_ROOT(v, elements, -1) :: g.roots;
                g.boxes := (v, elements) :: g.boxes;
              then ();
            case OcOp.POTENTIAL_ROOT
              algorithm
                args := callArgs(e);
                prio := match listGet(args, 2)
                  local Integer pv;
                  case Expression.INTEGER(value = pv) then pv;
                  else algorithm ocUnsupported("a potential root priority that is no literal"); then fail();
                end match;
                (v, elements) := sideElements(ocConnector(listHead(args), g), iterNames, dom, eq.source, ctx);
                g.roots := OC_ROOT(v, elements, prio) :: g.roots;
                g.boxes := (v, elements) :: g.boxes;
              then ();
            case OcOp.NOT_OPERATOR
              algorithm
                g := collectIsRoot(eq, iterNames, dom, ctx, g);
              then ();
            else algorithm ocUnsupported(Expression.toString(e)); then fail();
          end match;
        then ();

      else algorithm
        g := collectIsRoot(eq, iterNames, dom, ctx, g);
      then ();
    end match;
  end collectOc;

  function collectIsRoot
    "the elements of the isRoot arguments of an equation"
    input Equation eq;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input output OcGraph g;
  protected
    Pointer<OcGraph> gp = Pointer.create(g);
  algorithm
    _ := Equation.mapExp(eq, function collectIsRootExp(iterNames = iterNames, dom = dom, ctx = ctx, gp = gp, source = Equation.source(eq)));
    g := Pointer.access(gp);
  end collectIsRoot;

  function collectIsRootExp
    input output Expression exp;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input Pointer<OcGraph> gp;
    input DAE.ElementSource source;
  algorithm
    _ := Expression.map(exp, function collectIsRootCall(iterNames = iterNames, dom = dom, ctx = ctx, gp = gp, source = source));
  end collectIsRootExp;

  function collectIsRootCall
    input output Expression exp;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input Pointer<OcGraph> gp;
    input DAE.ElementSource source;
  protected
    OcGraph g;
    Integer v;
    Box elements;
  algorithm
    () := match connectionsOperator(exp)
      case OcOp.NOT_OPERATOR then ();
      case OcOp.IS_ROOT
        algorithm
          g := Pointer.access(gp);
          (v, elements) := sideElements(ocConnector(listHead(callArgs(exp)), g), iterNames, dom, source, ctx);
          g.boxes := (v, elements) :: g.boxes;
          Pointer.update(gp, g);
        then ();
      else algorithm ocUnsupported(Expression.toString(exp)); then fail();
    end match;
  end collectIsRootCall;

  function piecesOf
    "the pieces of the elements (that have to be whole pieces)"
    input Integer v;
    input Box elements;
    input Sets sets;
    input list<Aff> facts;
    output list<Integer> pieces = {};
  protected
    Box pbox;
  algorithm
    for p in sets.vertexPieces[v] loop
      pbox := Vector.get(sets.pieceBox, p);
      if boxEmpty(boxInter(elements, pbox, facts), facts) <> YES then
        if not boxContains(elements, pbox, facts) then
          ocUnsupported("elements that are no whole pieces");
        end if;
        pieces := p :: pieces;
      end if;
    end for;
  end piecesOf;

  function rootsOfSet
    "the root pieces of a set: its definite root, else its potential root of the
     smallest priority, both unique per component of the set"
    input list<Integer> members;
    input UnorderedMap<Integer, Integer> priority "piece -> smallest priority, -1 for a definite root";
    input Sets sets;
    input Vector<Vertex> vertices;
    input list<Aff> facts;
    output list<Integer> roots = {};
  protected
    UnorderedMap<Integer, ClassNodes> cls;
    list<Integer> free, cands;
    Integer best = -2, pr;
    UnorderedSet<Integer> free_set;
    Poly count;
    Integer c;
    Sym off;
  algorithm
    for m in members loop
      if UnorderedMap.contains(m, priority) then
        pr := UnorderedMap.getOrFail(m, priority);
        if best == -2 or pr < best then
          best := pr;
        end if;
      end if;
    end for;
    if best == -2 then
      return;
    end if;
    cands := list(m for m guard UnorderedMap.contains(m, priority) and UnorderedMap.getOrFail(m, priority) == best in members);
    (cls, free) := setFreeClasses(members, sets, facts);
    if listEmpty(free) then
      // one component: exactly one root element
      count := polyConst(0);
      for m in cands loop
        count := polyAdd(count, boxCount(Vector.get(sets.pieceBox, m), facts));
      end for;
      if not polyEq(count, polyConst(1)) then
        ocUnsupported(polyString(count) + " roots in one component");
      end if;
    else
      // a component for every value of the free dimensions: one root piece,
      // all of its other dimensions single elements
      if listLength(cands) <> 1 then
        ocUnsupported("several roots in one component");
      end if;
      free_set := UnorderedSet.fromList(free, Util.id, intEq);
      for d in 1:listLength(Vector.get(sets.pieceBox, listHead(cands))) loop
        (c, off) := dimFind(sets, dimNode(sets, listHead(cands), d), facts);
        if not UnorderedSet.contains(c, free_set) and
           not symEq(ivLo(listGet(Vector.get(sets.pieceBox, listHead(cands)), d)), ivHi(listGet(Vector.get(sets.pieceBox, listHead(cands)), d))) then
          ocUnsupported("several roots in one component");
        end if;
      end for;
    end if;
    roots := cands;
  end rootsOfSet;

  function evalIsRoot
    "isRoot of elements: true if all of them are roots, false if none"
    input Integer v;
    input Box elements;
    input Sets sets;
    input UnorderedSet<Integer> roots;
    input list<Aff> facts;
    output Boolean isRoot;
  protected
    list<Integer> pieces = piecesOf(v, elements, sets, facts);
    Boolean all_roots = true, any_root = false;
  algorithm
    for p in pieces loop
      if UnorderedSet.contains(p, roots) then
        any_root := true;
      else
        all_roots := false;
      end if;
    end for;
    if any_root and not all_roots then
      ocUnsupported("isRoot of elements of which only some are roots");
    end if;
    isRoot := any_root;
  end evalIsRoot;

  function rewriteOc
    "the equations with isRoot evaluated and the Connections operators removed"
    input Equation eq;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input OcGraph g;
    input Sets sets;
    input UnorderedSet<Integer> roots;
    input list<Aff> facts;
    output Equation outEq;
  protected
    Sym lo, hi;
  algorithm
    outEq := match eq
      local
        Expression range;
      case Equation.FOR(range = SOME(range as Expression.RANGE()))
        algorithm
          lo := expToSym(range.start, ctx, eq.source);
          hi := expToSym(range.stop, ctx, eq.source);
          eq.body := list(rewriteOc(b, listAppend(iterNames, {InstNode.name(eq.iterator)}), listAppend(dom, {IV(lo, hi)}),
            ctx, g, sets, roots, facts) for b in eq.body);
        then eq;
      else Equation.mapExp(eq, function rewriteIsRootExp(iterNames = iterNames, dom = dom, ctx = ctx, g = g,
        sets = sets, roots = roots, facts = facts, source = Equation.source(eq)));
    end match;
  end rewriteOc;

  function rewriteIsRootExp
    input output Expression exp;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input OcGraph g;
    input Sets sets;
    input UnorderedSet<Integer> roots;
    input list<Aff> facts;
    input DAE.ElementSource source;
  algorithm
    exp := Expression.map(exp, function rewriteIsRootCall(iterNames = iterNames, dom = dom, ctx = ctx, g = g,
      sets = sets, roots = roots, facts = facts, source = source));
  end rewriteIsRootExp;

  function rewriteIsRootCall
    input output Expression exp;
    input list<String> iterNames;
    input Box dom;
    input Context ctx;
    input OcGraph g;
    input Sets sets;
    input UnorderedSet<Integer> roots;
    input list<Aff> facts;
    input DAE.ElementSource source;
  protected
    Integer v;
    Box elements;
  algorithm
    () := match connectionsOperator(exp)
      case OcOp.IS_ROOT
        algorithm
          (v, elements) := sideElements(ocConnector(listHead(callArgs(exp)), g), iterNames, dom, source, ctx);
          exp := Expression.BOOLEAN(evalIsRoot(v, elements, sets, roots, facts));
        then ();
      else ();
    end match;
  end rewriteIsRootCall;

  function isConnectionsOperatorCall
    input Expression exp;
    output Boolean b = connectionsOperator(exp) <> OcOp.NOT_OPERATOR;
  end isConnectionsOperatorCall;

  function hasConnectionsOperator
    input Expression exp;
    output Boolean b;
  algorithm
    b := Expression.contains(exp, isConnectionsOperatorCall);
  end hasConnectionsOperator;

  function resolveOverconstrainedSymbolic
    input output FlatModel flatModel;
  protected
    Context ctx;
    OcGraph g;
    Sets g1, g2;
    list<Aff> facts1, facts2;
    Vector<Vertex> v1, v2;
    Poly c1, c2, b;
    UnorderedMap<Integer, Integer> priority;
    UnorderedSet<Integer> roots;
    Integer pr;
    Option<Expression> obind;
    UnorderedMap<String, String> members;
    UnorderedSet<String> prefixes;
  algorithm
    ctx := CONTEXT(Vector.new<Vertex>(), UnorderedMap.new<Integer>(stringHashDjb2, stringEq),
      UnorderedMap.new<Expression>(stringHashDjb2, stringEq), UnorderedMap.new<Variable>(stringHashDjb2, stringEq),
      UnorderedSet.new(stringHashDjb2, stringEq), UnorderedMap.new<VertexList>(stringHashDjb2, stringEq),
      UnorderedMap.new<Aff>(stringHashDjb2, stringEq));
    for var in flatModel.variables loop
      UnorderedMap.add(ComponentRef.toString(var.name), var, ctx.variables);
      obind := Binding.getExpOpt(var.binding);
      if isSome(obind) and hasConnectionsOperator(Util.getOption(obind)) then
        ocUnsupported("a Connections operator in the binding of " + ComponentRef.toString(var.name));
      end if;
    end for;
    for eq in flatModel.initialEquations loop
      _ := Equation.mapExp(eq, failOnConnectionsOperator);
    end for;

    (members, prefixes) := ocMembers(flatModel.variables);
    g := OC_GRAPH(members, prefixes, {}, {}, {}, {});
    for eq in flatModel.equations loop
      g := collectOc(eq, {}, {}, ctx, g);
    end for;

    // G1 (connections) and G2 (connections and branches), on copies of the
    // vertices (the sets add virtual hubs to them)
    v1 := Vector.copy(ctx.vertices);
    v2 := Vector.copy(ctx.vertices);
    (g1, facts1) := connectionSets(v1, g.connections, g.boxes);
    (g2, facts2) := connectionSets(v2, listAppend(g.connections, g.branches), g.boxes);
    c1 := componentCount(g1, v1, facts1);
    c2 := componentCount(g2, v2, facts2);
    b := polyConst(0);
    for e in g.branches loop
      b := polyAdd(b, boxCount(e.dom, facts2));
    end for;
    if Flags.isSet(Flags.CGRAPH) then
      print("NFResizableConnections: components of the connections " + polyString(c1) + ", branches " + polyString(b) +
        ", components " + polyString(c2) + "\n");
    end if;
    if not polyEq(polySub(c1, b), c2) then
      ocUnsupported("the branches close loops (broken connections)");
    end if;

    // the roots: the smallest priority of every piece, -1 for a definite root
    priority := UnorderedMap.new<Integer>(Util.id, intEq);
    for r in g.roots loop
      for p in piecesOf(r.vertex, r.elements, g2, facts2) loop
        UnorderedMap.addUpdate(p, function minPriority(pr = r.priority), priority);
      end for;
    end for;
    roots := UnorderedSet.new(Util.id, intEq);
    for set_members in setGroups(g2) loop
      for p in rootsOfSet(set_members, priority, g2, v2, facts2) loop
        UnorderedSet.add(p, roots);
      end for;
    end for;

    flatModel.equations := removeGraphOperators(flatModel.equations);
    flatModel.equations := list(rewriteOc(eq, {}, {}, ctx, g, g2, roots, facts2) for eq in flatModel.equations);
  end resolveOverconstrainedSymbolic;

  function removeGraphOperators
    "removes Connections.root, potentialRoot and branch, also inside for loops;
     a for loop with nothing else is removed"
    input list<Equation> equations;
    output list<Equation> outEquations = {};
  algorithm
    for eq in equations loop
      outEquations := match eq
        local
          Expression e;
        case Equation.NORETCALL(exp = e)
          guard connectionsOperator(e) == OcOp.ROOT or
                connectionsOperator(e) == OcOp.POTENTIAL_ROOT or
                connectionsOperator(e) == OcOp.BRANCH
          then outEquations;
        case Equation.FOR()
          algorithm
            eq.body := removeGraphOperators(eq.body);
          then if listEmpty(eq.body) then outEquations else eq :: outEquations;
        else eq :: outEquations;
      end match;
    end for;
    outEquations := listReverseInPlace(outEquations);
  end removeGraphOperators;

  function minPriority
    input Option<Integer> old;
    input Integer pr;
    output Integer res = if isSome(old) then intMin(Util.getOption(old), pr) else pr;
  end minPriority;

  function failOnConnectionsOperator
    input output Expression exp;
  algorithm
    if hasConnectionsOperator(exp) then
      ocUnsupported("a Connections operator in an initial equation");
    end if;
  end failOnConnectionsOperator;

  // ---------------------------------------------------------------------------
  // entry point
  // ---------------------------------------------------------------------------

public
  function resolveOverconstrained
    "Connections.root, potentialRoot, branch and isRoot of overconstrained
     connectors with symbolic sizes (the graph does not depend on the sizes).
     Returns false without changing the model if this is not supported, the
     caller uses the classic graph on the unrolled connections then."
    input output FlatModel flatModel;
    output Boolean ok;
  algorithm
    ErrorExt.setCheckpoint(getInstanceName());
    try
      flatModel := resolveOverconstrainedSymbolic(flatModel);
      ok := true;
      ErrorExt.delCheckpoint(getInstanceName());
    else
      ok := false;
      ErrorExt.rollBack(getInstanceName());
    end try;
  end resolveOverconstrained;

  // ---------------------------------------------------------------------------
  // structural sizes
  // ---------------------------------------------------------------------------

  function fixStructuralSizes
    "Size parameters bounding an unconnected flow piece that is empty at their values are not
     resizable: other values would add unconnected elements (e.g. npipes for connects to p[1], p[2])."
    input Sets sets;
    input Context ctx;
    input array<list<ConnVar>> flows;
    input list<Aff> facts;
    output UnorderedSet<String> fixed = UnorderedSet.new(stringHashDjb2, stringEq);
  protected
    Integer n = Vector.size(sets.pieceVertex), v;
    array<Integer> count = arrayCreate(n, 0);
    list<String> names;
  algorithm
    for p in 1:n loop
      count[pieceFind(sets, p)] := count[pieceFind(sets, p)] + 1;
    end for;
    for p in 1:n loop
      v := Vector.get(sets.pieceVertex, p);
      if count[pieceFind(sets, p)] == 1 and not listEmpty(flows[v]) then
        for iv in Vector.get(sets.pieceBox, p) loop
          if ivEmpty(iv, facts) == MAYBE and actuallyEmpty(iv, ctx.params) then
            for t in symParams(iv.lo, symParams(iv.hi, {})) loop
              UnorderedSet.add(t, fixed);
            end for;
          end if;
        end for;
      end if;
    end for;

    names := List.sort(UnorderedSet.toList(fixed), stringGreater);
    if not listEmpty(names) and Flags.isSet(Flags.DUMP_RESIZABLE) then
      Error.addCompilerWarning("--resizableArrays: the parameters " + stringDelimitList(names, ", ") +
        " cannot be used to resize the model, other values would leave connectors unconnected. They keep their values.");
    end if;
  end fixStructuralSizes;

  function evaluateFixedSizes
    "replaces the fixed size parameters by their values in all expressions and dimensions"
    input output FlatModel flatModel;
    input UnorderedSet<String> fixed;
  protected
    UnorderedMap<String, Expression> values = UnorderedMap.new<Expression>(stringHashDjb2, stringEq);
  algorithm
    if UnorderedSet.isEmpty(fixed) then
      return;
    end if;
    for var in flatModel.variables loop
      if UnorderedSet.contains(ComponentRef.toString(var.name), fixed) then
        UnorderedMap.add(ComponentRef.toString(var.name),
          SimplifyExp.simplify(Expression.map(Expression.fromCref(var.name), Expression.replaceResizableParameter)), values);
      end if;
    end for;
    flatModel := replaceSizes(flatModel, values);
  end evaluateFixedSizes;

  function replaceSizes
    "replaces size parameters by expressions in all expressions and dimensions"
    input output FlatModel flatModel;
    input UnorderedMap<String, Expression> values;
  algorithm
    flatModel.variables := list(Variable.applyToType(v, function Type.applyToDims(func =
      function fixedDimension(values = values))) for v in flatModel.variables);
    flatModel := FlatModel.mapExp(flatModel, function Expression.map(func = function fixedExp(values = values)));
    flatModel.equations := list(Equation.map(eq, function fixedEquationType(values = values)) for eq in flatModel.equations);
    flatModel.initialEquations := list(Equation.map(eq, function fixedEquationType(values = values)) for eq in flatModel.initialEquations);
  end replaceSizes;

  function fixedExp
    input output Expression exp;
    input UnorderedMap<String, Expression> values;
  algorithm
    exp := match exp
      case Expression.CREF() guard UnorderedMap.contains(ComponentRef.toString(exp.cref), values)
        then UnorderedMap.getOrFail(ComponentRef.toString(exp.cref), values);
      else Expression.applyToType(exp, function Type.applyToDims(func = function fixedDimension(values = values)));
    end match;
  end fixedExp;

  function fixedDimension
    input output Dimension dim;
    input UnorderedMap<String, Expression> values;
  protected
    Expression e;
  algorithm
    dim := match dim
      case Dimension.RESIZABLE() algorithm
        e := Expression.map(dim.exp, function fixedExp(values = values));
      then if referenceEq(e, dim.exp) then dim else Dimension.fromExp(SimplifyExp.simplify(e), dim.var);
      else dim;
    end match;
  end fixedDimension;

  function fixedEquationType
    input output Equation eq;
    input UnorderedMap<String, Expression> values;
  algorithm
    eq := match eq
      case Equation.EQUALITY() algorithm
        eq.ty := Type.applyToDims(eq.ty, function fixedDimension(values = values));
      then eq;
      else eq;
    end match;
  end fixedEquationType;

  function fixedEmpty
    "the piece is empty for the actual values of its sizes, which are all fixed"
    input Integer p;
    input Sets sets;
    input UnorderedSet<String> fixed;
    input UnorderedMap<String, Expression> params;
    output Boolean empty = false;
  algorithm
    for iv in Vector.get(sets.pieceBox, p) loop
      if List.all(symParams(iv.lo, symParams(iv.hi, {})), function UnorderedSet.contains(set = fixed)) and actuallyEmpty(iv, params) then
        empty := true;
        return;
      end if;
    end for;
  end fixedEmpty;

  function actuallyEmpty
    "the interval is empty with the actual values of the size parameters"
    input Iv iv;
    input UnorderedMap<String, Expression> params;
    output Boolean empty;
  protected
    Expression lo, hi;
  algorithm
    lo := SimplifyExp.simplify(Expression.map(symToExp(iv.lo, params), Expression.replaceResizableParameter));
    hi := SimplifyExp.simplify(Expression.map(symToExp(iv.hi, params), Expression.replaceResizableParameter));
    empty := match (lo, hi)
      local
        Integer l, h;
      case (Expression.INTEGER(value = l), Expression.INTEGER(value = h)) then h < l;
      else false;
    end match;
  end actuallyEmpty;

  function symParams
    "the size parameters of a bound"
    input Sym s;
    input output list<String> names;
  protected
    String n;
  algorithm
    for t in s.terms loop
      for a in t loop
        for k in a.k loop
          (n, _) := k;
          names := n :: names;
        end for;
      end for;
    end for;
  end symParams;

  // ---------------------------------------------------------------------------
  // stream connectors
  // ---------------------------------------------------------------------------

  type Pieces = list<Integer>;

  function resolveStreams
    "replaces inStream(c[i].s) of connectors in the symbolic sets: the connector
     itself if it is not connected, the other connector of a set of two, the
     mixing of the other connectors of a larger set"
    input output FlatModel flatModel;
    input Sets sets;
    input Context ctx;
    input array<list<ConnVar>> streams;
    input array<list<ConnVar>> flows;
    input list<Aff> facts;
    input UnorderedSet<String> fixed;
  protected
    UnorderedMap<Integer, Pieces> groups = UnorderedMap.new<Pieces>(Util.id, intEq) "set root -> pieces";
    UnorderedMap<ComponentRef, Variable> variables = UnorderedMap.new<Variable>(ComponentRef.hash, ComponentRef.isEqual);
    Integer r;
  algorithm
    for var in flatModel.variables loop
      UnorderedMap.add(var.name, var, variables);
    end for;
    for p in Vector.size(sets.pieceVertex):-1:1 loop
      r := pieceFind(sets, p);
      UnorderedMap.add(r, p :: UnorderedMap.getOrDefault(r, groups, {}), groups);
    end for;
    flatModel := FlatModel.mapExp(flatModel, function Expression.map(func =
      function evalInStream(sets = sets, ctx = ctx, streams = streams, flows = flows, facts = facts, groups = groups, fixed = fixed, variables = variables)));
  end resolveStreams;

  function evalInStream
    input output Expression exp;
    input Sets sets;
    input Context ctx;
    input array<list<ConnVar>> streams;
    input array<list<ConnVar>> flows;
    input list<Aff> facts;
    input UnorderedMap<Integer, Pieces> groups;
    input UnorderedSet<String> fixed;
    input UnorderedMap<ComponentRef, Variable> variables;
  algorithm
    exp := match exp
      local
        Expression arg;
      case Expression.CALL() guard Call.isNamed(exp.call, "inStream") algorithm
        {arg} := Call.arguments(exp.call);
      then match arg
        case Expression.CREF() then inStreamExp(arg.cref, sets, ctx, streams, flows, facts, groups, fixed, variables);
        else exp;
      end match;
      case Expression.CALL() guard Call.isNamed(exp.call, "actualStream") algorithm
        unsupported("actualStream", DAE.emptyElementSource);
      then fail();
      else exp;
    end match;
  end evalInStream;

  function inStreamExp
    "inStream of a connector element, piecewise over the pieces of its connector array"
    input ComponentRef cref;
    input Sets sets;
    input Context ctx;
    input array<list<ConnVar>> streams;
    input array<list<ConnVar>> flows;
    input list<Aff> facts;
    input UnorderedMap<Integer, Pieces> groups;
    input UnorderedSet<String> fixed;
    input UnorderedMap<ComponentRef, Variable> variables;
    output Expression exp;
  protected
    ComponentRef cr, c;
    Option<Integer> ov = NONE();
    Integer v;
    list<Expression> idx;
    list<ConnVar> cvs;
    ConnVar cv;
    Box vbox, box;
    list<tuple<Expression, Expression>> branches = {};
    Expression cond, val;
    Option<Expression> ocond;
  algorithm
    cr := ComponentRef.fillSubscripts(cref);
    // the connector: the longest prefix that is a connector array of the sets
    c := cr;
    while not ComponentRef.isEmpty(c) loop
      ov := lookupConnector(c, false, ctx);
      if isSome(ov) then
        break;
      end if;
      c := ComponentRef.rest(c);
    end while;
    if isNone(ov) then
      // not connected: inStream(c.s) = c.s
      exp := Expression.fromCref(cref);
      return;
    end if;
    SOME(v) := ov;
    cvs := list(s for s guard ComponentRef.isEqual(ComponentRef.stripSubscriptsAll(s.cref), ComponentRef.stripSubscriptsAll(cref)) in streams[v]);
    if listEmpty(cvs) then
      unsupported("inStream of " + ComponentRef.toString(cref) + " (no stream variable of a connector)", DAE.emptyElementSource);
    end if;
    cv := listHead(cvs);
    idx := list(match s
        case Subscript.INDEX() then s.index;
        else algorithm
          unsupported("inStream of " + ComponentRef.toString(cref) + " (not a single connector)", DAE.emptyElementSource);
        then fail();
      end match for s in ComponentRef.subscriptsAllFlat(c));
    vbox := vertexBox(ctx.vertices, v);

    for p in sets.vertexPieces[v] loop
      box := Vector.get(sets.pieceBox, p);
      if boxEmpty(box, facts) <> YES and not fixedEmpty(p, sets, fixed, ctx.params) then
        val := pieceInStream(p, idx, cref, cv, sets, ctx, streams, flows, facts, groups, fixed, variables);
        ocond := pieceCondition(idx, box, vbox, ctx.params);
        branches := (Util.getOptionOrDefault(ocond, Expression.BOOLEAN(true)), val) :: branches;
      end if;
    end for;
    if listEmpty(branches) then
      exp := Expression.fromCref(cref);
      return;
    end if;
    // the last piece without condition, the others as if-expression in front
    (_, exp) :: branches := branches;
    for b in branches loop
      (cond, val) := b;
      exp := Expression.IF(Expression.typeOf(val), cond, val, exp);
    end for;
  end inStreamExp;

  function pieceCondition
    "the indices are in the box of the piece, NONE if it holds for the whole connector array"
    input list<Expression> idx;
    input Box box;
    input Box vbox;
    input UnorderedMap<String, Expression> params;
    output Option<Expression> cond = NONE();
  protected
    Expression c, prev;
    Iv iv, viv;
    list<Iv> ivs = box, vivs = vbox;
  algorithm
    for i in idx loop
      iv :: ivs := ivs;
      viv :: vivs := vivs;
      // no condition for a dimension the piece covers completely
      if not (symEq(iv.lo, viv.lo) and symEq(iv.hi, viv.hi)) then
        if symEq(iv.lo, iv.hi) then
          c := Expression.RELATION(i, Operator.makeEqual(Type.INTEGER()), symToExp(iv.lo, params), -1);
        else
          c := Expression.LBINARY(
            Expression.RELATION(symToExp(iv.lo, params), Operator.makeLessEq(Type.INTEGER()), i, -1),
            Operator.makeAnd(Type.BOOLEAN()),
            Expression.RELATION(i, Operator.makeLessEq(Type.INTEGER()), symToExp(iv.hi, params), -1));
        end if;
        if isSome(cond) then
          SOME(prev) := cond;
          c := Expression.LBINARY(prev, Operator.makeAnd(Type.BOOLEAN()), c);
        end if;
        cond := SOME(c);
      end if;
    end for;
  end pieceCondition;

  function pieceInStream
    "inStream of an element of a piece: the element itself if it is the only
     connector of its set, the other connector of a set of two (element-wise),
     the mixing of the other connectors of a larger set of inside connectors"
    input Integer p;
    input list<Expression> idx;
    input ComponentRef cref;
    input ConnVar cv;
    input Sets sets;
    input Context ctx;
    input array<list<ConnVar>> streams;
    input array<list<ConnVar>> flows;
    input list<Aff> facts;
    input UnorderedMap<Integer, Pieces> groups;
    input UnorderedSet<String> fixed;
    input UnorderedMap<ComponentRef, Variable> variables;
    output Expression exp;
  protected
    list<Integer> members, real, free;
    Integer c;
    Boolean elementwise;
    Iv iv;
    Connector conn;
    list<Connector> inside = {};
    Expression e;
    ComponentRef cr;
  algorithm
    members := UnorderedMap.getOrFail(pieceFind(sets, p), groups);
    real := list(m for m guard isSome(vertexConn(ctx.vertices, Vector.get(sets.pieceVertex, m))) and
      (m == p or not isNoFlowInside(Vector.get(sets.pieceVertex, m), ctx.vertices, flows, ctx.variables)) in members);
    (_, free) := setFreeClasses(members, sets, facts);
    if listLength(real) == 1 then
      exp := Expression.fromCref(cref);
      return;
    end if;
    // element-wise: every dimension of a single element or in a free class
    elementwise := true;
    for m in real loop
      for d in 1:listLength(Vector.get(sets.pieceBox, m)) loop
        (c, _) := dimFind(sets, dimNode(sets, m, d), facts);
        iv := listGet(Vector.get(sets.pieceBox, m), d);
        if not (List.contains(free, c, intEq) or symEq(iv.lo, iv.hi)) then
          elementwise := false;
        end if;
      end for;
    end for;
    if not elementwise then
      unsupported("inStream of " + ComponentRef.toString(cref) + " (a connection set that is not element-wise)", DAE.emptyElementSource);
    end if;

    if listLength(real) == 2 then
      (exp, conn) := memberStream(listHead(list(m for m guard m <> p in real)), p, idx, cref, cv, sets, ctx, streams, facts);
      // one inside and one outside connector: inStream(c1.s) = inStream(c2.s)
      if Connector.isOutside(conn) then
        exp := inStreamExp(Expression.toCref(exp), sets, ctx, streams, flows, facts, groups, fixed, variables);
      end if;
      return;
    end if;

    for q in real loop
      if q <> p then
        (e, conn) := memberStream(q, p, idx, cref, cv, sets, ctx, streams, facts);
        if Connector.isOutside(conn) then
          unsupported("inStream of " + ComponentRef.toString(cref) + " (a connection set of more than two connectors with an outside connector)", DAE.emptyElementSource);
        end if;
        cr := Expression.toCref(e);
        inside := Connector.fromFacedCref(cr, ComponentRef.getSubscriptedType(cr), Face.INSIDE, DAE.emptyElementSource) :: inside;
      end if;
    end for;
    exp := ConnectEquations.insideStreamMixing(cref, listReverseInPlace(inside), variables);
  end pieceInStream;

  function memberStream
    "the stream variable of the element of member q of a set that is connected to
     the element idx of piece p"
    input Integer q;
    input Integer p;
    input list<Expression> idx;
    input ComponentRef cref;
    input ConnVar cv;
    input Sets sets;
    input Context ctx;
    input array<list<ConnVar>> streams;
    input list<Aff> facts;
    output Expression exp;
    output Connector conn;
  protected
    Integer c, cq, qv;
    Sym off, offq;
    list<Subscript> qsubs = {}, msubs;
    Boolean found;
    Iv iv;
    list<ConnVar> qcvs;
    ConnVar qcv;
  algorithm
    qv := Vector.get(sets.pieceVertex, q);
    SOME(conn) := vertexConn(ctx.vertices, qv);

    // the coordinate of a class is index + offset of the node: map p to q
    for dq in 1:listLength(Vector.get(sets.pieceBox, q)) loop
      (cq, offq) := dimFind(sets, dimNode(sets, q, dq), facts);
      iv := listGet(Vector.get(sets.pieceBox, q), dq);
      found := symEq(iv.lo, iv.hi);
      if found then
        qsubs := Subscript.INDEX(symToExp(iv.lo, ctx.params)) :: qsubs;
      end if;
      for d in 1:listLength(idx) loop
        if found then
          break;
        end if;
        (c, off) := dimFind(sets, dimNode(sets, p, d), facts);
        if c == cq then
          qsubs := Subscript.INDEX(SimplifyExp.simplify(Expression.MULTARY({listGet(idx, d), symToExp(off, ctx.params)},
            {symToExp(offq, ctx.params)}, Operator.makeAdd(Type.INTEGER())))) :: qsubs;
          found := true;
          break;
        end if;
      end for;
      if not found then
        unsupported("inStream of " + ComponentRef.toString(cref) + " (a connection with different dimensions)", DAE.emptyElementSource);
      end if;
    end for;
    qsubs := listReverseInPlace(qsubs);

    qcvs := list(s for s guard s.member == cv.member in streams[qv]);
    if listEmpty(qcvs) then
      unsupported("inStream of " + ComponentRef.toString(cref) + " (no stream variable " + cv.member + " in the connected connector)", DAE.emptyElementSource);
    end if;
    qcv := listHead(qcvs);
    exp := applyConnSubs(qcv.cref, qcv.connDims, qsubs);
    // the subscripts of the variable inside the connector, e.g. [k] of c.s[k]
    msubs := List.stripN(ComponentRef.subscriptsAllFlat(ComponentRef.fillSubscripts(cref)), listLength(idx));
    if not List.all(msubs, Subscript.isWhole) then
      exp := Expression.applySubscripts(msubs, exp);
    end if;
  end memberStream;

  function resolve
    "Generates the connection equations of the connect equations of the model
     with symbolic sizes and adds them to the equations."
    input output FlatModel flatModel;
  protected
    list<Equation> conns, eql;
    Context ctx;
    list<Edge> edges = {};
    Sets sets;
    list<Aff> facts;
    array<list<ConnVar>> potentials, flows, streams;
    ComponentRef c;
    UnorderedSet<String> fixed;
    UnorderedMap<String, Aff> aliases = UnorderedMap.new<Aff>(stringHashDjb2, stringEq);
    Integer n_aliases;
  algorithm
    (conns, eql) := List.splitOnTrue(flatModel.equations, isConnection);
    // a new size alias (addSizeAlias) changes the vertices, start over
    while true loop
      ctx := CONTEXT(Vector.new<Vertex>(), UnorderedMap.new<Integer>(stringHashDjb2, stringEq),
        UnorderedMap.new<Expression>(stringHashDjb2, stringEq), UnorderedMap.new<Variable>(stringHashDjb2, stringEq),
        literalConnectors(conns), UnorderedMap.new<VertexList>(stringHashDjb2, stringEq), aliases);
      n_aliases := UnorderedMap.size(aliases);
      for var in flatModel.variables loop
        UnorderedMap.add(ComponentRef.toString(var.name), var, ctx.variables);
      end for;

      // every connector with flow variables is a vertex: unconnected flows are zero
      for var in flatModel.variables loop
        if Variable.isFlow(var) then
          c := ComponentRef.rest(var.name);
          if not ComponentRef.isEmpty(c) then
            connectorVertices(c, ElementSource.createElementSource(var.info), ctx);
          end if;
        end if;
      end for;

      edges := {};
      for eq in conns loop
        edges := collectEdges(eq, {}, {}, ctx, edges);
      end for;
      if UnorderedMap.size(aliases) == n_aliases then
        break;
      end if;
    end while;
    edges := coalesceEdges(listReverseInPlace(edges));
    eql := listAppend(eql, List.flatten(list(removeConnections(eq, ctx) for eq in conns)));

    (sets, facts) := connectionSets(ctx.vertices, edges);
    if Flags.isSet(Flags.DUMP_SET_BASED_GRAPHS) then
      dumpSets(sets, ctx.vertices, facts);
    end if;

    (potentials, flows, streams) := connectorVariables(flatModel.variables, ctx.vertices, ctx.vertexIndex, ctx.elements);
    fixed := fixStructuralSizes(sets, ctx, flows, facts);
    flatModel.equations := listAppend(eql, generateEquations(sets, ctx.vertices, potentials, flows, streams, ctx.params, ctx.variables, facts, fixed));
    flatModel := resolveStreams(flatModel, sets, ctx, streams, flows, facts, fixed);
    flatModel := evaluateFixedSizes(flatModel, fixed);
    flatModel := applySizeAliases(flatModel, ctx);
  end resolve;

  annotation(__OpenModelica_Interface="nf_frontend");
end NFResizableConnections;

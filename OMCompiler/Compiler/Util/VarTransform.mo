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

encapsulated package VarTransform
" file:        VarTransform.mo
  package:     VarTransform
  description: VarTransform contains a Binary Tree representation of variable replacements.


  This module contain a Binary tree representation of variable replacements
  along with some functions for performing replacements of variables in equations"

public import DAE;
public import HashTable2;
public import HashTable3;
protected import MetaModelica.Dangerous.listReverseInPlace;

public
uniontype VariableReplacements
"VariableReplacements consists of a mapping between variables and expressions, the first binary tree of this type.
 To eliminate a variable from an equation system a replacement rule varname->expression is added to this
 datatype.
 To be able to update these replacement rules incrementally a backward lookup mechanism is also required.
 For instance, having a rule a->b and adding a rule b->c requires to find the first rule a->b and update it to
 a->c. This is what the second binary tree is used for."
  record REPLACEMENTS
    HashTable2.HashTable hashTable "src -> dst, used for replacing. src is variable, dst is expression.";
    HashTable3.HashTable invHashTable "dst -> list of sources. dst is a variable, sources are variables.";
  end REPLACEMENTS;

end VariableReplacements;

protected import BaseHashTable;
protected import ComponentReference;
protected import ComponentReferenceBasics;
//protected import Debug;
protected import Expression;
protected import ExpressionBasics;
protected import ExpressionSimplify;
protected import List;

public function emptyReplacements "
  Returns an empty set of replacement rules
"
  output VariableReplacements outVariableReplacements;
algorithm
  outVariableReplacements:=
  match ()
      local HashTable2.HashTable ht;
        HashTable3.HashTable invHt;
    case ()
      algorithm
        ht := HashTable2.emptyHashTable();
        invHt := HashTable3.emptyHashTable();
      then
        REPLACEMENTS(ht,invHt);
  end match;
end emptyReplacements;

public function emptyReplacementsSized "
  Returns an empty set of replacement rules, giving a size of hashtables to allocate
"
  input Integer size;
  output VariableReplacements outVariableReplacements;
algorithm
  outVariableReplacements:=
  match size
      local HashTable2.HashTable ht;
        HashTable3.HashTable invHt;
    case _
      algorithm
        ht := HashTable2.emptyHashTableSized(size);
        invHt := HashTable3.emptyHashTableSized(size);
      then
        REPLACEMENTS(ht,invHt);
  end match;
end emptyReplacementsSized;

public function addReplacementLst " adds several replacements given by list of crefs and list of expressions by repeatedly calling addReplacement"
  input VariableReplacements inRepl;
  input list<DAE.ComponentRef> crs;
  input list<DAE.Exp> dsts;
  output VariableReplacements repl;
algorithm
  repl := match (inRepl,crs,dsts)
    local
      DAE.ComponentRef cr;
      DAE.Exp dst;
      list<DAE.ComponentRef> crrest;
      list<DAE.Exp> dstrest;

    case (repl,{},{}) then repl;
    case (repl,cr::crrest,dst::dstrest) algorithm
      repl := addReplacement(repl,cr,dst);
      repl := addReplacementLst(repl,crrest,dstrest);
    then repl;
  end match;
end addReplacementLst;

public function addReplacement "
  Adds a replacement rule to the set of replacement rules given as argument.
  If a replacement rule a->b already exists and we add a new rule b->c then
  the rule a->b is updated to a->c. This is done using the make_transitive
  function.
"
  input VariableReplacements repl;
  input DAE.ComponentRef inSrc;
  input DAE.Exp inDst;
  output VariableReplacements outRepl;
algorithm
  outRepl:=
  matchcontinue (repl,inSrc,inDst)
    local
      DAE.ComponentRef src,src_1;
      DAE.Exp dst,dst_1;
      HashTable2.HashTable ht,ht_1;
      HashTable3.HashTable invHt,invHt_1;
    // PA: Commented out this, since it will only slow things down without adding any functionality.
    // Once match is available as a complement to matchcontinue, this case could be useful again.
    //case ((repl as REPLACEMENTS(ht,invHt)),src,dst) /* source dest */
     // equation
     //   olddst = BaseHashTable.get(src, ht) "if rule a->b exists, fail" ;
     // then
     //   fail();

    case ((REPLACEMENTS()),src,dst)
      algorithm
        (REPLACEMENTS(ht,invHt),src_1,dst_1) := makeTransitive(repl, src, dst);
        /*s1 = ComponentReferenceBasics.printComponentRefStr(src);
        s2 = ExpressionBasics.printExpStr(dst);
        s3 = ComponentReferenceBasics.printComponentRefStr(src_1);
        s4 = ExpressionBasics.printExpStr(dst_1);
        s = stringAppendList(
          {"add_replacement(",s1,", ",s2,") -> add_replacement(",s3,
          ", ",s4,")\n"});
          print(s);
        Debug.fprint(Flags.ADD_REPL, s);*/
        ht_1 := BaseHashTable.add((src_1, dst_1),ht);
        invHt_1 := addReplacementInv(invHt, src_1, dst_1);
      then
        REPLACEMENTS(ht_1,invHt_1);
    else
      algorithm
        print("-add_replacement failed\n");
      then
        fail();
  end matchcontinue;
end addReplacement;

public function addReplacementNoTransitive "Similar to addReplacement but
does not make transitive replacement rules.
"
  input VariableReplacements repl;
  input DAE.ComponentRef src;
  input DAE.Exp dst;
  output VariableReplacements outRepl = repl;
protected
  HashTable2.HashTable ht;
  HashTable3.HashTable invHt;
algorithm
  REPLACEMENTS(ht,invHt) := outRepl;
  ht := BaseHashTable.add((src, dst), ht);
  invHt := addReplacementInv(invHt, src, dst);
  outRepl := REPLACEMENTS(ht,invHt);
end addReplacementNoTransitive;

protected function addReplacementInv "
  Helper function to addReplacement
  Adds the inverse rule of a replacement to the second binary tree
  of VariableReplacements.
"
  input HashTable3.HashTable invHt;
  input DAE.ComponentRef src;
  input DAE.Exp dst;
  output HashTable3.HashTable outInvHt;
algorithm
  outInvHt:=
  match dst
    local
      HashTable3.HashTable invHt_1;
      list<DAE.ComponentRef> dests;
    case _ algorithm
      dests := Expression.extractCrefsFromExp(dst);
      invHt_1 := List.fold1r(dests,addReplacementInv2,src,invHt);
      then
        invHt_1;
  end match;
end addReplacementInv;

protected function addReplacementInv2 "
  Helper function to addReplacementInv
  Adds the inverse rule for one of the variables of a replacement to the second binary tree
  of VariableReplacements.
  Since a replacement is on the form var -> expression of vars(v1,v2,...,vn) the inverse binary tree
  contains rules for v1 -> var, v2 -> var, ...., vn -> var so that any of the variables of the expression
  will update the rule.
"
  input HashTable3.HashTable invHt;
  input DAE.ComponentRef dst;
  input DAE.ComponentRef src;
  output HashTable3.HashTable outInvHt;
protected
  list<DAE.ComponentRef> srcs;
algorithm
  if BaseHashTable.hasKey(dst,invHt) then
    // previous elt for dst -> src, append.
    srcs := BaseHashTable.get(dst,invHt);
    srcs := amortizeUnion(src::srcs);//List.union({},src::srcs);
    outInvHt := BaseHashTable.add((dst, srcs),invHt);
  else
    // No previous elt for dst -> src
    outInvHt := BaseHashTable.add((dst, {src}),invHt);
  end if;
end addReplacementInv2;

protected function amortizeUnion "performs listUnion but in an 'amortized' way, by only doing it occasionally"
  input list<DAE.ComponentRef> inCrefs;
  output list<DAE.ComponentRef> crefs;
algorithm
  crefs := match inCrefs
    case _ guard intMod(listLength(inCrefs),7)==0 // Experiments performed on different values: {{5, 102}, {6, 99}, {7, 98.8}, {8, 101}, {10, 101}, 20, 104}}
      then List.union({},inCrefs);
    else inCrefs;
  end match;
end amortizeUnion;

protected function makeTransitive "
  This function takes a set of replacement rules and a new replacement rule
  in the form of two ComponentRef:s and makes sure the new replacement rule
  is replaced with the transitive value.
  For example, if we have the rule a->b and a new rule c->a it is changed to c->b.
  Also, if we have a rule a->b and a new rule b->c then the -old- rule a->b is changed
  to a->c.
  For arbitrary expressions: if we have a rule ax-> expr(b1,..,bn) and a new rule c->expr(a1,ax,..,an)
  it is changed to c-> expr(a1,expr(b1,...,bn),..,an).
  And similary for a rule ax -> expr(b1,bx,..,bn) and a new rule bx->expr(c1,..,cn) then old rule is changed to
  ax -> expr(b1,expr(c1,..,cn),..,bn).
"
  input VariableReplacements repl;
  input DAE.ComponentRef src;
  input DAE.Exp dst;
  output VariableReplacements outRepl;
  output DAE.ComponentRef outSrc;
  output DAE.Exp outDst;
algorithm
  (outRepl,outSrc,outDst):=
  match dst
    local
      VariableReplacements repl_1,repl_2;
      DAE.ComponentRef src_1,src_2;
      DAE.Exp dst_1,dst_2,dst_3;

    case _
      algorithm
        (repl_1,src_1,dst_1) := makeTransitive1(repl, src, dst);
        (repl_2,src_2,dst_2) := makeTransitive2(repl_1, src_1, dst_1);
        (dst_3,_) := ExpressionSimplify.simplify1(dst_2) "to remove e.g. --a";
      then
        (repl_2,src_2,dst_3);
  end match;
end makeTransitive;

protected function makeTransitive1 "
  helper function to makeTransitive
"
  input VariableReplacements repl;
  input DAE.ComponentRef src;
  input DAE.Exp dst;
  output VariableReplacements outRepl;
  output DAE.ComponentRef outSrc;
  output DAE.Exp outDst;
algorithm
  (outRepl,outSrc,outDst):=
  matchcontinue repl
    local
      list<DAE.ComponentRef> lst;
      VariableReplacements repl_1,singleRepl;
      HashTable3.HashTable invHt;
      // old rule a->expr(b1,..,bn) must be updated to a->expr(c_exp,...,bn) when new rule b1->c_exp
      // is introduced
    case REPLACEMENTS(_,invHt)
      algorithm
        lst := BaseHashTable.get(src, invHt);
        singleRepl := addReplacementNoTransitive(emptyReplacementsSized(53),src,dst);
        repl_1 := makeTransitive12(lst,repl,singleRepl);
      then
        (repl_1,src,dst);
    else (repl,src,dst);
  end matchcontinue;
end makeTransitive1;

protected function makeTransitive12 "Helper function to makeTransitive1
For each old rule a->expr(b1,..,bn) update dest by applying the new rule passed as argument
in singleRepl."
  input list<DAE.ComponentRef> lst;
  input VariableReplacements repl;
  input VariableReplacements singleRepl "contain one replacement rule: the rule to be added";
  output VariableReplacements outRepl;
algorithm
  outRepl := match(lst, repl)
    local
      DAE.Exp crDst;
      DAE.ComponentRef cr;
      list<DAE.ComponentRef> crs;
      VariableReplacements repl1,repl2;
      HashTable2.HashTable ht;
    case({}, _) then repl;
    case(cr::crs, REPLACEMENTS(hashTable=ht))
      algorithm
        crDst := BaseHashTable.get(cr,ht);
        (crDst,_) := replaceExp(crDst,singleRepl,NONE());
        repl1 := addReplacementNoTransitive(repl,cr,crDst) "add updated old rule";
        repl2 := makeTransitive12(crs,repl1,singleRepl);
      then repl2;
  end match;
end makeTransitive12;

protected function makeTransitive2 "
  Helper function to makeTransitive
"
  input VariableReplacements repl;
  input DAE.ComponentRef src;
  input DAE.Exp dst;
  output VariableReplacements outRepl;
  output DAE.ComponentRef outSrc;
  output DAE.Exp outDst;
algorithm
  (outRepl,outSrc,outDst):=
  matchcontinue dst
    local
      DAE.Exp dst_1;
      // for rule a->b1+..+bn, replace all b1 to bn's in the expression;
    case _
      algorithm
        (dst_1,_) := replaceExp(dst,repl,NONE());
      then
        (repl,src,dst_1);
        // replace Exp failed, keep old rule.
    else (repl,src,dst);  /* dst has no own replacement, return */
  end matchcontinue;
end makeTransitive2;

public function getReplacement "
  Retrives a replacement variable given a set of replacement rules and a
  source variable.
"
  input VariableReplacements inVariableReplacements;
  input DAE.ComponentRef inComponentRef;
  output DAE.Exp outComponentRef;
algorithm
  outComponentRef:=
  match (inVariableReplacements,inComponentRef)
    local
      DAE.ComponentRef src;
      DAE.Exp dst;
      HashTable2.HashTable ht;
    case (REPLACEMENTS(hashTable=ht),src)
      algorithm
        dst := BaseHashTable.get(src,ht);
      then
        dst;
  end match;
end getReplacement;

public function avoidDoubleHashLookup "
Author BZ 200X-XX modified 2008-06
When adding replacement rules, we might not have the correct type availible at the moment.
Then DAE.T_UNKNOWN_DEFAULT is used, so when replacing exp and finding DAE.T_UNKNOWN(_), we use the
type of the expression to be replaced instead.
TODO: find out why array residual functions containing arrays as xloc[] does not work,
      doing that will allow us to use this function for all crefs."
  input DAE.Exp inExp;
  input DAE.Type inType;
  output DAE.Exp outExp;
algorithm  outExp := matchcontinue inExp
  local DAE.ComponentRef cr;
  case DAE.CREF(cr,DAE.T_UNKNOWN()) then Expression.makeCrefExp(cr,inType);
  else inExp;
  end matchcontinue;
end avoidDoubleHashLookup;

public function replaceExp
  input DAE.Exp inExp;
  input VariableReplacements inVarReplacements;
  input Option<FuncTypeExp_ExpToBoolean> inCondition;
  output DAE.Exp outExp;
  output Boolean replacementPerformed;
  partial function FuncTypeExp_ExpToBoolean
    input DAE.Exp inExp;
    output Boolean outBoolean;
  end FuncTypeExp_ExpToBoolean;
algorithm

  outExp := inExp;

  if replaceExpCond(inCondition, inExp) then
    (outExp, _) := Expression.traverseExpBottomUp(inExp, function replaceExpCref(inVarReplacements = inVarReplacements, inCondition=inCondition), true);
  end if;

  replacementPerformed := not referenceEq(outExp, inExp);
end replaceExp;


protected function replaceExpCref
  input DAE.Exp inExp;
  input VariableReplacements inVarReplacements;
  input Option<FuncTypeExp_ExpToBoolean> inCondition;
  input Boolean inReplacementPerformed;
  output DAE.Exp outExp;
  output Boolean replacementPerformed;
  partial function FuncTypeExp_ExpToBoolean
    input DAE.Exp inExp;
    output Boolean outBoolean;
  end FuncTypeExp_ExpToBoolean;
algorithm

  if not replaceExpCond(inCondition, inExp) then
    Error.addInternalError("Got exp to replace when condition is not allowing replacements. Check traversal.", sourceInfo());
  end if;

  replacementPerformed := false;
  outExp := inExp;

  () := match inExp
    local
      DAE.ComponentRef cr;

    case DAE.CREF(componentRef = cr) algorithm
      try
        outExp := getReplacement(inVarReplacements, cr);
        outExp := avoidDoubleHashLookup(outExp, inExp.ty);
        replacementPerformed := true;
      else
      end try;
    then ();

    else ();

  end match;
end replaceExpCref;

protected function replaceExpCond "function replaceExpCond(cond,e) => true &

  Helper function to replace_Expression. Evaluates a condition function if
  SOME otherwise returns true.
"
  input Option<FuncTypeExp_ExpToBoolean> inFuncTypeExpExpToBooleanOption;
  input DAE.Exp inExp;
  output Boolean outBoolean;
  partial function FuncTypeExp_ExpToBoolean
    input DAE.Exp inExp;
    output Boolean outBoolean;
  end FuncTypeExp_ExpToBoolean;
algorithm
  outBoolean:=
  match (inFuncTypeExpExpToBooleanOption,inExp)
    local
      Boolean res;
      FuncTypeExp_ExpToBoolean cond;
      DAE.Exp e;
    case (SOME(cond),e) /* cond e */
      algorithm
        res := cond(e);
      then
        res;
    else true;
  end match;
end replaceExpCond;

annotation(__OpenModelica_Interface="frontend_base");
end VarTransform;

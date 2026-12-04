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

encapsulated package PrefixUtil
" file:         PrefixUtil.mo
  package:     PrefixUtil
  description: PrefixUtil management


  When instantiating an expression, there is a prefix that
  has to be added to each variable name to be able to use it in the
  flattened equation set.

  A prefix for a variable x could be for example a.b.c so that the
  fully qualified name is a.b.c.x."


public import Absyn;
public import AbsynUtil;
public import DAE;
public import File;
public import SCode;
public import InnerOuter;
public import ClassInf;

protected

type InstanceHierarchy = InnerOuter.InstHierarchy "an instance hierarchy";

import ComponentReference;
protected import ComponentReferenceBasics;
import Error;
import Expression;
import ExpressionDump;
import List;
import Print;
//import Util;
import MetaModelica.Dangerous;

public function printComponentPrefixStr "Prints a Prefix to a string. Rather slow..."
  input DAE.ComponentPrefix pre;
  output String outString;
algorithm
  outString :=  match pre
    local

    case DAE.NOCOMPPRE() then "<Prefix.NOCOMPPRE()>";
    case DAE.PRE(next=DAE.NOCOMPPRE(), subscripts={}) then pre.prefix;
    case DAE.PRE(next=DAE.NOCOMPPRE()) then pre.prefix + "[" + ExpressionDump.printSubscriptLstStr(pre.subscripts) + "]";
    case DAE.PRE(subscripts={}) then printComponentPrefixStr(pre.next)+"."+pre.prefix;
    case DAE.PRE() then printComponentPrefixStr(pre.next)+"."+pre.prefix + "[" + ExpressionDump.printSubscriptLstStr(pre.subscripts) + "]";
  end match;
end printComponentPrefixStr;

public function printPrefixStr "Prints a Prefix to a string."
  input DAE.Prefix inPrefix;
  output String outString;
algorithm
  outString :=  matchcontinue inPrefix
    local
      String str,s,rest_1,s_1,s_2;
      DAE.ComponentPrefix rest;
      DAE.ClassPrefix cp;
      list<DAE.Subscript> ss;

    case DAE.NOPRE() then "<Prefix.NOPRE()>";
    case DAE.PREFIX(DAE.NOCOMPPRE(),_) then "<Prefix.PREFIX(DAE.NOCOMPPRE())>";
    case DAE.PREFIX(DAE.PRE(str,_,{},DAE.NOCOMPPRE(),_,_),_) then str;
    case DAE.PREFIX(DAE.PRE(str,_,ss,DAE.NOCOMPPRE(),_,_),_)
      algorithm
        s := stringAppend(str, "[" + stringDelimitList(
          List.map(ss, ExpressionDump.subscriptString), ", ") + "]");
      then
        s;
    case DAE.PREFIX(DAE.PRE(str,_,{},rest,_,_),cp)
      algorithm
        rest_1 := printPrefixStr(DAE.PREFIX(rest,cp));
        s := stringAppend(rest_1, ".");
        s_1 := stringAppend(s, str);
      then
        s_1;
    case DAE.PREFIX(DAE.PRE(str,_,ss,rest,_,_),cp)
      algorithm
        rest_1 := printPrefixStr(DAE.PREFIX(rest,cp));
        s := stringAppend(rest_1, ".");
        s_1 := stringAppend(s, str);
        s_2 := stringAppend(s_1, "[" + stringDelimitList(
          List.map(ss, ExpressionDump.subscriptString), ", ") + "]");
      then
        s_2;
  end matchcontinue;
end printPrefixStr;

public function printPrefixStr2 "Prints a Prefix to a string. Designed to be used in Error messages to produce qualified component names"
  input DAE.Prefix inPrefix;
  output String outString;
algorithm
  outString :=  match inPrefix
  local
    DAE.Prefix p;
  case DAE.NOPRE() then "";
  case DAE.PREFIX(DAE.NOCOMPPRE(),_) then "";
  case p then printPrefixStr(p)+".";
  end match;
end printPrefixStr2;

public function printPrefixStr3 "Prints a Prefix to a string as a component name. Designed to be used in Error messages"
  input DAE.Prefix inPrefix;
  output String outString;
algorithm
  outString :=  match inPrefix
  local
    DAE.Prefix p;
  case DAE.NOPRE() then "<NO COMPONENT>";
  case DAE.PREFIX(DAE.NOCOMPPRE(),_) then "<NO COMPONENT>";
  case p then printPrefixStr(p);
  end match;
end printPrefixStr3;

public function printPrefixStrIgnoreNoPre "Prints a Prefix to a string as a component name. Designed to be used in Error messages"
  input DAE.Prefix inPrefix;
  output String outString;
algorithm
  outString :=  match inPrefix
  local
    DAE.Prefix p;
  case DAE.NOPRE() then "";
  case DAE.PREFIX(DAE.NOCOMPPRE(),_) then "";
  case p then printPrefixStr(p);
  end match;
end printPrefixStrIgnoreNoPre;

public function printPrefix "Prints a prefix to the Print buffer."
  input DAE.Prefix p;
protected
  String s;
algorithm
  s := printPrefixStr(p);
  Print.printBuf(s);
end printPrefix;

public function prefixAdd "This function is used to extend a prefix with another level.  If
  the prefix `a.b{10}.c\' is extended with `d\' and an empty subscript
  list, the resulting prefix is `a.b{10}.c.d\'.  Remember that
  prefixes components are stored in the opposite order from the
  normal order used when displaying them."
  input String inIdent;
  input list<DAE.Dimension> inType;
  input list<DAE.Subscript> inIntegerLst;
  input DAE.Prefix inPrefix;
  input SCode.Variability vt;
  input ClassInf.State ci_state;
  input SourceInfo inInfo;
  output DAE.Prefix outPrefix;
algorithm
  outPrefix := match (inIdent, inIntegerLst, inPrefix)
    local
      String i;
      list<DAE.Subscript> s;
      DAE.ComponentPrefix p;

    case (i, s, DAE.PREFIX(p,_))
      then DAE.PREFIX(DAE.PRE(i,inType,s,p,ci_state,inInfo),DAE.CLASSPRE(vt));

    case(i, s, DAE.NOPRE())
      then DAE.PREFIX(DAE.PRE(i,inType,s,DAE.NOCOMPPRE(),ci_state,inInfo),DAE.CLASSPRE(vt));
  end match;
end prefixAdd;

public function prefixFirst
  input DAE.Prefix inPrefix;
  output DAE.Prefix outPrefix;
algorithm
  outPrefix := match inPrefix
    local
      String a;
      list<DAE.Subscript> b;
      DAE.ClassPrefix cp;
      ClassInf.State ci_state;
      list<DAE.Dimension> pdims;
      SourceInfo info;

    case DAE.PREFIX(DAE.PRE(prefix = a, dimensions = pdims, subscripts = b,ci_state=ci_state, info = info),cp)
      then DAE.PREFIX(DAE.PRE(a,pdims,b,DAE.NOCOMPPRE(),ci_state,info),cp);
  end match;
end prefixFirst;

public function prefixFirstCref
  "Returns the first cref in the prefix."
  input DAE.Prefix inPrefix;
  output DAE.ComponentRef outCref;
protected
  String name;
  list<DAE.Subscript> subs;
algorithm
  DAE.PREFIX(compPre = DAE.PRE(prefix = name, subscripts = subs)) := inPrefix;
  outCref := DAE.CREF_IDENT(name, DAE.T_UNKNOWN_DEFAULT, subs);
end prefixFirstCref;

public function prefixLast "Returns the last NONPRE Prefix of a prefix"
  input DAE.Prefix inPrefix;
  output DAE.Prefix outPrefix;
algorithm
  outPrefix := match inPrefix
    local
      DAE.ComponentPrefix p;
      DAE.Prefix res;
      DAE.ClassPrefix cp;

    case res as DAE.PREFIX(DAE.PRE(next = DAE.NOCOMPPRE()),_) then res;

    case DAE.PREFIX(DAE.PRE(next = p),cp)
      algorithm
        res := prefixLast(DAE.PREFIX(p,cp));
      then
        res;
  end match;
end prefixLast;

public function prefixStripLast
"@author: adrpo
 remove the last prefix from the component prefix"
  input DAE.Prefix inPrefix;
  output DAE.Prefix outPrefix;
algorithm
  outPrefix := match inPrefix
    local
      DAE.ClassPrefix cp;
      DAE.ComponentPrefix compPre;
    // we can't remove what it isn't there!
    case DAE.NOPRE() then DAE.NOPRE();
    // if there isn't any next prefix, return DAE.NOPRE!
    case DAE.PREFIX(compPre,cp)
      algorithm
         compPre := compPreStripLast(compPre);
      then DAE.PREFIX(compPre,cp);
  end match;
end prefixStripLast;

protected function compPreStripLast
"@author: adrpo
 remove the last prefix from the component prefix"
  input DAE.ComponentPrefix inCompPrefix;
  output DAE.ComponentPrefix outCompPrefix;
algorithm
  outCompPrefix := match inCompPrefix
    local
      DAE.ComponentPrefix next;

    // nothing to remove!
    case DAE.NOCOMPPRE() then DAE.NOCOMPPRE();
    // we have something
    case DAE.PRE(next = next) then next;
   end match;
end compPreStripLast;

public function prefixPath "Prefix a Path variable by adding the supplied
  prefix to it and returning a new Path."
  input Absyn.Path inPath;
  input DAE.Prefix inPrefix;
  output Absyn.Path outPath;
algorithm
  outPath := match (inPath,inPrefix)
    local
      Absyn.Path p,p_1;
      String s;
      DAE.ComponentPrefix ss;
      DAE.ClassPrefix cp;

    case (p,DAE.NOPRE()) then p;
    case (p,DAE.PREFIX(DAE.PRE(prefix = s,next = DAE.NOCOMPPRE()),_))
      algorithm
        p_1 := Absyn.QUALIFIED(s,p);
      then p_1;
    case (p,DAE.PREFIX(DAE.PRE(prefix = s,next = ss),cp))
      algorithm
        p_1 := prefixPath(Absyn.QUALIFIED(s,p), DAE.PREFIX(ss,cp));
      then p_1;
  end match;
end prefixPath;

public function prefixToPath "Convert a Prefix to a Path"
  input DAE.Prefix inPrefix;
  output Absyn.Path outPath;
algorithm
  outPath := match inPrefix
    local
      DAE.ComponentPrefix ss;
    case DAE.PREFIX(ss,_) then componentPrefixToPath(ss);
  end match;
end prefixToPath;

public function identAndPrefixToPath "Convert a Ident/Prefix to a String"
  input String ident;
  input DAE.Prefix inPrefix;
  output String str;
algorithm
  str := AbsynUtil.pathString(PrefixUtil.prefixPath(Absyn.IDENT(ident),inPrefix));
end identAndPrefixToPath;

public function componentPrefixToPath "Convert a Prefix to a Path"
  input DAE.ComponentPrefix pre;
  output Absyn.Path path;
algorithm
  path := match pre
    local
      String s;
      DAE.ComponentPrefix ss;
    case DAE.PRE(prefix = s,next = DAE.NOCOMPPRE())
      then Absyn.IDENT(s);
    case DAE.PRE(prefix = s,next = ss)
      then Absyn.QUALIFIED(s,componentPrefixToPath(ss));
  end match;
end componentPrefixToPath;

public function prefixToCrefOpt "Convert a prefix to an optional component reference."
  input DAE.Prefix pre;
  output Option<DAE.ComponentRef> cref_1;
algorithm
  cref_1 := prefixToCrefOpt2(pre, NONE());
end prefixToCrefOpt;

public function prefixToCrefOpt2 "Convert a prefix to a component reference. Converting DAE.NOPRE with no
  component reference gives a NONE"
  input DAE.Prefix inPrefix;
  input Option<DAE.ComponentRef> inExpComponentRefOption;
  output Option<DAE.ComponentRef> outComponentRefOpt;
algorithm
  outComponentRefOpt := match (inPrefix,inExpComponentRefOption)
    local
      Option<DAE.ComponentRef> cref_1;
      DAE.ComponentRef cref,cref_;
      String i;
      list<DAE.Subscript> s;
      DAE.ComponentPrefix xs;
      DAE.ClassPrefix cp;

    case (DAE.NOPRE(),NONE()) then NONE();
    case (DAE.NOPRE(),SOME(cref)) then SOME(cref);
    case (DAE.PREFIX(DAE.NOCOMPPRE(),_),SOME(cref)) then SOME(cref);
    case (DAE.PREFIX(DAE.PRE(prefix = i,subscripts = s,next = xs),cp),NONE())
      algorithm
        cref_ := ComponentReferenceBasics.makeCrefIdent(i,DAE.T_COMPLEX(ClassInf.UNKNOWN(Absyn.IDENT("")), {}, NONE()),s);
        cref_1 := prefixToCrefOpt2(DAE.PREFIX(xs,cp), SOME(cref_));
      then
        cref_1;
    case (DAE.PREFIX(DAE.PRE(prefix = i,subscripts = s,next = xs),cp),SOME(cref))
      algorithm
        cref_ := ComponentReferenceBasics.makeCrefQual(i,DAE.T_COMPLEX(ClassInf.UNKNOWN(Absyn.IDENT("")), {}, NONE()),s,cref);
        cref_1 := prefixToCrefOpt2(DAE.PREFIX(xs,cp), SOME(cref_));
      then
        cref_1;
  end match;
end prefixToCrefOpt2;

public function makePrefixString "helper function for Mod.verifySingleMod, pretty output"
  input DAE.Prefix pre;
  output String str;
algorithm
  str := match pre
    case DAE.NOPRE() then "from top scope";
    case _
      algorithm
        str := "from calling scope: " + printPrefixStr(pre);
      then str;
  end match;
end makePrefixString;

public function isPrefix
  input DAE.Prefix prefix;
  output Boolean isPrefix;
algorithm
  isPrefix := match prefix
    case DAE.PREFIX() then true;
    else false;
  end match;
end isPrefix;

public function isNoPrefix
  input DAE.Prefix inPrefix;
  output Boolean outIsEmpty;
algorithm
  outIsEmpty := match inPrefix
    case DAE.NOPRE() then true;
    else false;
  end match;
end isNoPrefix;

public function getPrefixInfo
  input DAE.Prefix inPrefix;
  output SourceInfo outInfo;
algorithm
  outInfo := match inPrefix
    case DAE.PREFIX(compPre = DAE.PRE(info = outInfo)) then outInfo;
    else Absyn.dummyInfo;
  end match;
end getPrefixInfo;

public function prefixHashWork
  input DAE.ComponentPrefix inPrefix;
  input output Integer hash;
algorithm
  hash := match inPrefix
    case DAE.PRE() then prefixHashWork(inPrefix.next, 31*hash + stringHashDjb2(inPrefix.prefix));
    else hash;
  end match;
end prefixHashWork;

public function componentPrefixPathEqual
  input DAE.ComponentPrefix pre1,pre2;
  output Boolean eq;
algorithm
  eq := match (pre1,pre2)
    case (DAE.PRE(),DAE.PRE())
      then if pre1.prefix==pre2.prefix then componentPrefixPathEqual(pre1.next, pre2.next) else false;
    case (DAE.NOCOMPPRE(),DAE.NOCOMPPRE()) then true;
    else false;
  end match;
end componentPrefixPathEqual;

public function componentPrefix
  input DAE.Prefix inPrefix;
  output DAE.ComponentPrefix outPrefix;
algorithm
  outPrefix := match inPrefix
    case DAE.PREFIX() then inPrefix.compPre;
    else DAE.NOCOMPPRE();
  end match;
end componentPrefix;

public function writeComponentPrefix
  input File.File file;
  input DAE.ComponentPrefix pre;
  input File.Escape escape=File.Escape.None;
algorithm
  () := match pre
    case DAE.PRE(next=DAE.NOCOMPPRE())
    algorithm
      File.writeEscape(file, pre.prefix, escape);
      ComponentReference.writeSubscripts(file, pre.subscripts, escape);
    then ();
    case DAE.PRE()
    algorithm
      writeComponentPrefix(file, pre.next); // Stored in reverse order...
      File.writeEscape(file, pre.prefix, escape);
      ComponentReference.writeSubscripts(file, pre.subscripts, escape);
    then ();
    else ();
  end match;
end writeComponentPrefix;

public function hasSubs "Function: crefHaveSubs
  Checks whether Prefix has any subscripts, recursive "
  input DAE.ComponentPrefix pre;
  output Boolean ob;
algorithm
  ob := match pre
    case DAE.PRE(subscripts = {}) then hasSubs(pre.next);
    case DAE.PRE() then true;
    else false;
  end match;
end hasSubs;

function removeCompPrefixFromExps
  input DAE.Exp inExp;
  input DAE.ComponentPrefix inCompPref;
  output DAE.Exp outExp;
algorithm
  outExp := Expression.traverseExpBottomUp(inExp, function removeCompPrefixFromCrefExp(inCompPref = inCompPref), false);
end removeCompPrefixFromExps;

protected function removeCompPrefixFromCrefExp
  input DAE.Exp inExp;
  input Boolean inB;
  input DAE.ComponentPrefix inCompPref;
  output DAE.Exp outExp;
  output Boolean b;
algorithm
  (outExp,b) := match inExp
    local
      DAE.Exp exp;
      DAE.ComponentRef cref;

    case exp as DAE.CREF(DAE.CREF_QUAL())
      algorithm
        cref := removePrefixFromCref(exp.componentRef, inCompPref);
        exp.componentRef := cref;
      then
        (exp, true);

    else (inExp, inB);
  end match;
end removeCompPrefixFromCrefExp;

protected function removePrefixFromCref
  input DAE.ComponentRef inCref;
  input DAE.ComponentPrefix inCompPref;
  output DAE.ComponentRef outCref;
algorithm
  outCref := match (inCref, inCompPref)
    local
      DAE.ComponentRef cref;
      DAE.ComponentPrefix pref;

    case (_, DAE.NOCOMPPRE()) then inCref;
    case (DAE.CREF_IDENT(), _) then inCref;

    case (cref as DAE.CREF_QUAL(_), pref as DAE.PRE(next=DAE.NOCOMPPRE())) algorithm
      if stringEqual(cref.ident, pref.prefix) then
      else
      end if;
    then
      cref.componentRef;

    case (DAE.CREF_QUAL(_), pref as DAE.PRE(next=DAE.PRE(_))) algorithm
      cref := removePrefixFromCref(inCref,pref.next);
      pref.next := DAE.NOCOMPPRE();
      cref := removePrefixFromCref(cref,pref);
    then
      cref;

    case (_, DAE.PRE()) algorithm
      Error.addInternalError(getInstanceName() + " :Cref is not qualified but we have prefix to remove: " + ComponentReference.crefStr(inCref), sourceInfo());
    then
      fail();

    else algorithm
      Error.addInternalError(getInstanceName() + " :failed on cref: " + ComponentReference.crefStr(inCref), sourceInfo());
    then
      fail();
  end match;
end removePrefixFromCref;

annotation(__OpenModelica_Interface="frontend");
end PrefixUtil;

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

encapsulated package Inline
" file:        Inline.mo
  package:     Inline
  description: inline functions


  This module contains data structures and functions for inline functions.

  The entry point is the inlineCalls function, or inlineCallsInFunctions
  "

import Absyn;
import AbsynUtil;
import AvlSetPath;
import AvlTreePathFunction;
import BaseHashTable;
import DAE;
import HashTableCG;
import SCode;
import UnorderedMap;
import Util;

type Functiontuple = tuple<Option<AvlTreePathFunction.Tree>,list<DAE.InlineType>>;
type ArgMemo = UnorderedMap<DAE.ComponentRef, DAE.Exp>;
type ReplaceArgsTuple = tuple<list<tuple<DAE.ComponentRef,DAE.Exp>>,HashTableCG.HashTable,Boolean,ArgMemo>;

protected

import ClassInf;
import ComponentReference;
protected import ComponentReferenceBasics;
import DAEDump;
import DAEUtil;
import Debug;
import ElementSource;
import Error;
import Expression;
import ExpressionSimplify;
import Flags;
import HashTable2;
import List;
import Pointer;
import SCodeUtil;
import Types;
import TypesDump;
import VarTransform;
import ClassInfUtil;
import ExpressionBasics;

public function inlineStartAttribute
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  input DAE.ElementSource isource;
  input Functiontuple fns;
  output Option<DAE.VariableAttributes> outVariableAttributesOption;
  output DAE.ElementSource osource;
  output Boolean b;
algorithm
  (outVariableAttributesOption,osource,b):=matchcontinue inVariableAttributesOption
    local
      DAE.ElementSource source;
      DAE.Exp r;
      Option<DAE.Exp> quantity,unit,displayUnit,fixed,nominal,min,max;
      Option<DAE.StartOrigin> so, nominalOrigin;
      Option<DAE.StateSelect> stateSelectOption;
      Option<DAE.Uncertainty> uncertainOption;
      Option<DAE.Distribution> distributionOption;
      Option<DAE.Exp> equationBound;
      Option<Boolean> isProtected,finalPrefix;
    case NONE() then (NONE(),isource,false);
    case
      SOME(DAE.VAR_ATTR_REAL(quantity=quantity,unit=unit,displayUnit=displayUnit,min=min,max=max,start = SOME(r),
          fixed=fixed,nominal=nominal,stateSelectOption=stateSelectOption,uncertainOption=uncertainOption,
          distributionOption=distributionOption,equationBound=equationBound,isProtected=isProtected,finalPrefix=finalPrefix,
          startOrigin=so,nominalOrigin=nominalOrigin))
      algorithm
        (r,source,true,_) := inlineExp(r,fns,isource);
      then (SOME(DAE.VAR_ATTR_REAL(quantity,unit,displayUnit,min,max,SOME(r),fixed,nominal,
          stateSelectOption,uncertainOption,distributionOption,equationBound,isProtected,finalPrefix,so,nominalOrigin)),source,true);
    case SOME(DAE.VAR_ATTR_INT(quantity=quantity,min=min,max=max,start = SOME(r),
          fixed=fixed,uncertainOption=uncertainOption,distributionOption=distributionOption,equationBound=equationBound,
          isProtected=isProtected,finalPrefix=finalPrefix,startOrigin=so))
      algorithm
        (r,source,true,_) := inlineExp(r,fns,isource);
      then (SOME(DAE.VAR_ATTR_INT(quantity,min,max,SOME(r),fixed,uncertainOption,distributionOption,equationBound,isProtected,finalPrefix,so)),source,true);
    case SOME(DAE.VAR_ATTR_BOOL(quantity=quantity,start = SOME(r),
          fixed=fixed,equationBound=equationBound,isProtected=isProtected,finalPrefix=finalPrefix,startOrigin=so))
      algorithm
        (r,source,true,_) := inlineExp(r,fns,isource);
      then (SOME(DAE.VAR_ATTR_BOOL(quantity,SOME(r),fixed,equationBound,isProtected,finalPrefix,so)),source,true);
    case SOME(DAE.VAR_ATTR_STRING(quantity=quantity,start = SOME(r),fixed=fixed,
          equationBound=equationBound,isProtected=isProtected,finalPrefix=finalPrefix,startOrigin=so))
      algorithm
        (r,source,true,_) := inlineExp(r,fns,isource);
      then (SOME(DAE.VAR_ATTR_STRING(quantity,SOME(r),fixed,equationBound,isProtected,finalPrefix,so)),source,true);
    case SOME(DAE.VAR_ATTR_ENUMERATION(quantity=quantity,min=min,max=max,start = SOME(r),
          fixed=fixed,equationBound=equationBound,
          isProtected=isProtected,finalPrefix=finalPrefix,startOrigin=so))
      algorithm
        (r,source,true,_) := inlineExp(r,fns,isource);
      then (SOME(DAE.VAR_ATTR_ENUMERATION(quantity,min,max,SOME(r),fixed,equationBound,isProtected,finalPrefix,so)),source,true);
    else (inVariableAttributesOption,isource,false);
  end matchcontinue;
end inlineStartAttribute;

public function inlineCallsInFunctions
"inlines calls in DAEElements"
  input list<DAE.Function> inElementList;
  input Functiontuple inFunctions;
  output list<DAE.Function> outElementList;
protected
  list<DAE.Element> body;
  DAE.FunctionDefinition fn_def;
  list<DAE.FunctionDefinition> fn_defs;
algorithm
  outElementList := list(
    matchcontinue fn
      case DAE.FUNCTION(functions = (fn_def as DAE.FUNCTION_DEF()) :: fn_defs)
        algorithm
          (body, true) := inlineDAEElements(fn_def.body, inFunctions, {}, false);
          fn_def.body := body;
          fn.functions := fn_def :: fn_defs;
        then
          fn;

      case DAE.FUNCTION(functions = (fn_def as DAE.FUNCTION_EXT()) :: fn_defs)
        algorithm
          (body, true) := inlineDAEElements(fn_def.body, inFunctions, {}, false);
          fn_def.body := body;
          fn.functions := fn_def :: fn_defs;
        then
          fn;

      else fn;
    end matchcontinue
  for fn in inElementList);
end inlineCallsInFunctions;


protected function inlineDAEElementsLst
  input list<list<DAE.Element>> inElementList;
  input Functiontuple inFunctions;
  input list<list<DAE.Element>> iAcc;
  input Boolean iInlined;
  output list<list<DAE.Element>> outElementList;
  output Boolean OInlined;
algorithm
  (outElementList,OInlined) := match inElementList
    local
      list<DAE.Element> elem;
      list<list<DAE.Element>> rest,acc;
      Boolean inlined;
    case {} then (listReverse(iAcc),iInlined);
    case elem::rest
      algorithm
        (elem,inlined) := inlineDAEElements(elem,inFunctions,{},false);
        (acc,inlined) := inlineDAEElementsLst(rest,inFunctions,elem::iAcc,inlined or iInlined);
      then
        (acc,inlined);
  end match;
end inlineDAEElementsLst;

protected function inlineDAEElements
  input list<DAE.Element> inElementList;
  input Functiontuple inFunctions;
  input list<DAE.Element> iAcc;
  input Boolean iInlined;
  output list<DAE.Element> outElementList;
  output Boolean OInlined;
algorithm
  (outElementList,OInlined) := match inElementList
    local
      DAE.Element elem;
      list<DAE.Element> rest,acc;
      Boolean inlined;
    case {} then (listReverse(iAcc),iInlined);
    case elem::rest
      algorithm
        (elem,inlined) := inlineDAEElement(elem,inFunctions);
        (acc,inlined) := inlineDAEElements(rest,inFunctions,elem::iAcc,inlined or iInlined);
      then
        (acc,inlined);
  end match;
end inlineDAEElements;

protected function inlineDAEElement
"inlines calls in DAEElements"
  input DAE.Element inElement;
  input Functiontuple inFunctions;
  output DAE.Element outElement;
  output Boolean inlined;
algorithm
  (outElement,inlined) := matchcontinue(inElement,inFunctions)
    local
      Functiontuple fns;
      list<DAE.Element> elist,elist_1;
      list<list<DAE.Element>> dlist,dlist_1;
      DAE.Element el,el_1;
      DAE.ComponentRef componentRef;
      DAE.VarKind kind;
      DAE.VarDirection direction;
      DAE.VarParallelism parallelism;
      DAE.VarVisibility protection;
      DAE.Type ty;
      DAE.Exp binding,binding_1,exp,exp_1,exp1,exp1_1,exp2,exp2_1,exp3,exp3_1;
      DAE.InstDims dims;
      DAE.ConnectorType ct;
      Option<DAE.VariableAttributes> variableAttributesOption;
      Option<SCode.Comment> absynCommentOption;
      Absyn.InnerOuter innerOuter;
      Boolean e;
      DAE.Dimensions dimension;
      DAE.Algorithm alg,alg_1;
      String i;
      list<DAE.Exp> explst,explst_1;
      DAE.ElementSource source;
      DAE.EquationOrigin origin;
      Boolean b1,b2,b3;

    case (DAE.VAR(componentRef,kind,direction,parallelism,protection,ty,SOME(binding),dims,ct,
                 source,variableAttributesOption,absynCommentOption,innerOuter,e),fns)
      algorithm
        (binding_1,source,true,_) := inlineExp(binding,fns,source);
      then
        (DAE.VAR(componentRef,kind,direction,parallelism,protection,ty,SOME(binding_1),dims,ct,
                      source,variableAttributesOption,absynCommentOption,innerOuter,e),true);

    case (DAE.DEFINE(componentRef,exp,source) ,fns)
      algorithm
        (exp_1,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.DEFINE(componentRef,exp_1,source),true);

    case(DAE.INITIALDEFINE(componentRef,exp,source) ,fns)
      algorithm
        (exp_1,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.INITIALDEFINE(componentRef,exp_1,source),true);

    case(DAE.EQUATION(exp1,exp2,source),fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        true := b1 or b2;
      then
        (DAE.EQUATION(exp1_1,exp2_1,source),true);

    case(DAE.ARRAY_EQUATION(dimension,exp1,exp2,source),fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        true := b1 or b2;
      then
        (DAE.ARRAY_EQUATION(dimension,exp1_1,exp2_1,source),true);

    case(DAE.INITIAL_ARRAY_EQUATION(dimension,exp1,exp2,source,origin),fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        true := b1 or b2;
      then
        (DAE.INITIAL_ARRAY_EQUATION(dimension,exp1_1,exp2_1,source,origin),true);

    case(DAE.COMPLEX_EQUATION(exp1,exp2,source),fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        true := b1 or b2;
      then
        (DAE.COMPLEX_EQUATION(exp1_1,exp2_1,source),true);

    case(DAE.INITIAL_COMPLEX_EQUATION(exp1,exp2,source,origin),fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        true := b1 or b2;
      then
        (DAE.INITIAL_COMPLEX_EQUATION(exp1_1,exp2_1,source,origin),true);

    case(DAE.WHEN_EQUATION(exp,elist,SOME(el),source),fns)
      algorithm
        (exp_1,source,b1,_) := inlineExp(exp,fns,source);
        (elist_1,b2) := inlineDAEElements(elist,fns,{},false);
        (el_1,b3) := inlineDAEElement(el,fns);
        true := b1 or b2 or b3;
      then
        (DAE.WHEN_EQUATION(exp_1,elist_1,SOME(el_1),source),true);

    case(DAE.WHEN_EQUATION(exp,elist,NONE(),source),fns)
      algorithm
        (exp_1,source,b1,_) := inlineExp(exp,fns,source);
        (elist_1,b2) := inlineDAEElements(elist,fns,{},false);
        true := b1 or b2;
      then
        (DAE.WHEN_EQUATION(exp_1,elist_1,NONE(),source),true);

    case(DAE.IF_EQUATION(explst,dlist,elist,source) ,fns)
      algorithm
        (explst_1,source,b1) := inlineExps(explst,fns,source);
        (dlist_1,b2) := inlineDAEElementsLst(dlist,fns,{},false);
        (elist_1,b3) := inlineDAEElements(elist,fns,{},false);
        true := b1 or b2 or b3;
      then
        (DAE.IF_EQUATION(explst_1,dlist_1,elist_1,source),true);

    case(DAE.INITIAL_IF_EQUATION(explst,dlist,elist,source) ,fns)
      algorithm
        (explst_1,source,b1) := inlineExps(explst,fns,source);
        (dlist_1,b2) := inlineDAEElementsLst(dlist,fns,{},false);
        (elist_1,b3) := inlineDAEElements(elist,fns,{},false);
        true := b1 or b2 or b3;
      then
        (DAE.INITIAL_IF_EQUATION(explst_1,dlist_1,elist_1,source),true);

    case(DAE.INITIALEQUATION(exp1,exp2,source),fns)
      algorithm
        (exp1_1,source,_,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,_,_) := inlineExp(exp2,fns,source);
      then
        (DAE.INITIALEQUATION(exp1_1,exp2_1,source),true);

    case((DAE.ALGORITHM(alg,source)),fns)
      algorithm
        (alg_1,true) := inlineAlgorithm(alg,fns);
      then
        (DAE.ALGORITHM(alg_1,source),true);

    case((DAE.INITIALALGORITHM(alg,source)) ,fns)
      algorithm
        (alg_1,true) := inlineAlgorithm(alg,fns);
      then
        (DAE.INITIALALGORITHM(alg_1,source),true);

    case(DAE.COMP(i,elist,source,absynCommentOption),fns)
      algorithm
        (elist_1,true) := inlineDAEElements(elist,fns,{},false);
      then
        (DAE.COMP(i,elist_1,source,absynCommentOption),true);

    case(DAE.ASSERT(exp1,exp2,exp3,source) ,fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        (exp3_1,source,b3,_) := inlineExp(exp3,fns,source);
        true := b1 or b2 or b3;
      then
        (DAE.ASSERT(exp1_1,exp2_1,exp3_1,source),true);

    case(DAE.INITIAL_ASSERT(exp1,exp2,exp3,source) ,fns)
      algorithm
        (exp1_1,source,b1,_) := inlineExp(exp1,fns,source);
        (exp2_1,source,b2,_) := inlineExp(exp2,fns,source);
        (exp3_1,source,b3,_) := inlineExp(exp3,fns,source);
        true := b1 or b2 or b3;
      then
        (DAE.INITIAL_ASSERT(exp1_1,exp2_1,exp3_1,source),true);

    case(DAE.TERMINATE(exp,source),fns)
      algorithm
        (exp_1,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.TERMINATE(exp_1,source),true);

    case(DAE.INITIAL_TERMINATE(exp,source),fns)
      algorithm
        (exp_1,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.INITIAL_TERMINATE(exp_1,source),true);

    case(DAE.REINIT(componentRef,exp,source),fns)
      algorithm
        (exp_1,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.REINIT(componentRef,exp_1,source),true);

    case(DAE.NORETCALL(exp,source),fns)
      algorithm
        (exp,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.NORETCALL(exp,source),true);

    case(DAE.INITIAL_NORETCALL(exp,source),fns)
      algorithm
        (exp,source,true,_) := inlineExp(exp,fns,source);
      then
        (DAE.INITIAL_NORETCALL(exp,source),true);

    case(el,_)
      then
        (el,false);
  end matchcontinue;
end inlineDAEElement;

public function inlineAlgorithm
"inline calls in an DAE.Algorithm"
  input DAE.Algorithm inAlgorithm;
  input Functiontuple inElementList;
  output DAE.Algorithm outAlgorithm;
  output Boolean inlined;
algorithm
  (outAlgorithm,inlined) := match(inAlgorithm,inElementList)
    local
      list<DAE.Statement> stmts,stmts_1;
      Functiontuple fns;
    case(DAE.ALGORITHM_STMTS(stmts),fns)
      algorithm
        (stmts_1,inlined) := inlineStatements(stmts,fns,{},false);
      then
        (DAE.ALGORITHM_STMTS(stmts_1),inlined);
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("Inline.inlineAlgorithm failed\n");
      then
        fail();
  end match;
end inlineAlgorithm;

public function inlineStatements
  input list<DAE.Statement> inStatements;
  input Functiontuple inElementList;
  input list<DAE.Statement> iAcc;
  input Boolean iInlined;
  output list<DAE.Statement> outStatements;
  output Boolean OInlined;
algorithm
  (outStatements,OInlined) := match inStatements
    local
      DAE.Statement stmt;
      list<DAE.Statement> rest,acc;
      Boolean inlined;
    case {} then (listReverse(iAcc),iInlined);
    case stmt::rest
      algorithm
        (stmt,inlined) := inlineStatement(stmt,inElementList);
        (acc,inlined) := inlineStatements(rest,inElementList,stmt::iAcc,inlined or iInlined);
      then
        (acc,inlined);
  end match;
end inlineStatements;

protected function inlineStatement
"inlines calls in an DAE.Statement"
  input DAE.Statement inStatement;
  input Functiontuple inElementList;
  output DAE.Statement outStatement;
  output Boolean inlined;
algorithm
  (outStatement,inlined) := matchcontinue(inStatement,inElementList)
    local
      Functiontuple fns;
      DAE.Statement stmt,stmt_1;
      DAE.Type t;
      DAE.Exp e,e_1,e1,e1_1,e2,e2_1,e3,e3_1;
      list<DAE.Exp> explst,explst_1;
      DAE.Else a_else,a_else_1;
      list<DAE.Statement> stmts,stmts_1;
      Boolean b,b1,b2,b3;
      String i;
      DAE.ElementSource source;
      list<DAE.ComponentRef> conditions;
      Boolean initialCall;
      list<tuple<DAE.ComponentRef, array<DAE.Exp>>> sub_iters;
    case (DAE.STMT_ASSIGN(t,e1,e2,source),fns)
      algorithm
        (e1_1,source,b1,_) := inlineExp(e1,fns,source);
        (e2_1,source,b2,_) := inlineExp(e2,fns,source);
        true := b1 or b2;
      then
        (DAE.STMT_ASSIGN(t,e1_1,e2_1,source),true);
    case(DAE.STMT_TUPLE_ASSIGN(t,explst,e,source),fns)
      algorithm
        (explst_1,source,b1) := inlineExps(explst,fns,source);
        (e_1,source,b2,_) := inlineExp(e,fns,source);
        true := b1 or b2;
      then
        (DAE.STMT_TUPLE_ASSIGN(t,explst_1,e_1,source),true);
    case(DAE.STMT_ASSIGN_ARR(t,e1,e2,source),fns)
      algorithm
        (e1_1,source,b1,_) := inlineExp(e1,fns,source);
        (e2_1,source,b2,_) := inlineExp(e2,fns,source);
        true := b1 or b2;
      then
        (DAE.STMT_ASSIGN_ARR(t,e1_1,e2_1,source),true);
    case(DAE.STMT_IF(e,stmts,a_else,source),fns)
      algorithm
        (e_1,source,b1,_) := inlineExp(e,fns,source);
        (stmts_1,b2) := inlineStatements(stmts,fns,{},false);
        (a_else_1,source,b3) := inlineElse(a_else,fns,source);
        true := b1 or b2 or b3;
      then
        (DAE.STMT_IF(e_1,stmts_1,a_else_1,source),true);
    case(DAE.STMT_FOR(t,b,i,e,stmts,source,sub_iters),fns)
      algorithm
        (e_1,source,b1,_) := inlineExp(e,fns,source);
        (stmts_1,b2) := inlineStatements(stmts,fns,{},false);
        true := b1 or b2;
      then
        (DAE.STMT_FOR(t,b,i,e_1,stmts_1,source,sub_iters),true);
    case(DAE.STMT_WHILE(e,stmts,source),fns)
      algorithm
        (e_1,source,b1,_) := inlineExp(e,fns,source);
        (stmts_1,b2) := inlineStatements(stmts,fns,{},false);
        true := b1 or b2;
      then
        (DAE.STMT_WHILE(e_1,stmts_1,source),true);
    case(DAE.STMT_WHEN(e,conditions,initialCall,stmts,SOME(stmt),source),fns)
      algorithm
        (e_1,source,b1,_) := inlineExp(e,fns,source);
        (stmts_1,b2) := inlineStatements(stmts,fns,{},false);
        (stmt_1,b3) := inlineStatement(stmt,fns);
        true := b1 or b2 or b3;
      then
        (DAE.STMT_WHEN(e_1,conditions,initialCall,stmts_1,SOME(stmt_1),source),true);
    case(DAE.STMT_WHEN(e,conditions,initialCall,stmts,NONE(),source),fns)
      algorithm
        (e_1,source,b1,_) := inlineExp(e,fns,source);
        (stmts_1,b2) := inlineStatements(stmts,fns,{},false);
        true := b1 or b2;
      then
        (DAE.STMT_WHEN(e_1,conditions,initialCall,stmts_1,NONE(),source),true);
    case(DAE.STMT_ASSERT(e1,e2,e3,source),fns)
      algorithm
        (e1_1,source,b1,_) := inlineExp(e1,fns,source);
        (e2_1,source,b2,_) := inlineExp(e2,fns,source);
        (e3_1,source,b3,_) := inlineExp(e3,fns,source);
        true := b1 or b2 or b3;
      then
        (DAE.STMT_ASSERT(e1_1,e2_1,e3_1,source),true);
    case(DAE.STMT_TERMINATE(e,source),fns)
      algorithm
        (e_1,source,true,_) := inlineExp(e,fns,source);
      then
        (DAE.STMT_TERMINATE(e_1,source),true);
    case(DAE.STMT_REINIT(e1,e2,source),fns)
      algorithm
        (e1_1,source,b1,_) := inlineExp(e1,fns,source);
        (e2_1,source,b2,_) := inlineExp(e2,fns,source);
        true := b1 or b2;
      then
        (DAE.STMT_REINIT(e1_1,e2_1,source),true);
    case(DAE.STMT_NORETCALL(e,source),fns)
      algorithm
        (e_1,source,true,_) := inlineExp(e,fns,source);
      then
        (DAE.STMT_NORETCALL(e_1,source),true);
    case(stmt,_) then (stmt,false);
  end matchcontinue;
end inlineStatement;

protected function inlineElse
"inlines calls in an DAE.Else"
  input DAE.Else inElse;
  input Functiontuple inElementList;
  input DAE.ElementSource inSource;
  output DAE.Else outElse;
  output DAE.ElementSource outSource;
  output Boolean inlined;
algorithm
  (outElse,outSource,inlined) := matchcontinue(inElse,inElementList,inSource)
    local
      Functiontuple fns;
      DAE.Else a_else,a_else_1;
      DAE.Exp e,e_1;
      list<DAE.Statement> stmts,stmts_1;
      DAE.ElementSource source;
      Boolean b1,b2,b3;
    case (DAE.ELSEIF(e,stmts,a_else),fns,source)
      algorithm
        (e_1,source,b1,_) := inlineExp(e,fns,source);
        (stmts_1,b2) := inlineStatements(stmts,fns,{},false);
        (a_else_1,source,b3) := inlineElse(a_else,fns,source);
        true := b1 or b2 or b3;
      then
        (DAE.ELSEIF(e_1,stmts_1,a_else_1),source,true);
    case (DAE.ELSE(stmts),fns,source)
      algorithm
        (stmts_1,true) := inlineStatements(stmts,fns,{},false);
      then
        (DAE.ELSE(stmts_1),source,true);
    case (a_else,_,source) then (a_else,source,false);
  end matchcontinue;
end inlineElse;

public function inlineExpOpt "
function: inlineExpOpt
  inlines calls in an DAE.Exp"
  input Option<DAE.Exp> inExpOption;
  input Functiontuple inElementList;
  input DAE.ElementSource inSource;
  output Option<DAE.Exp> outExpOption;
  output DAE.ElementSource outSource;
  output Boolean inlined;
algorithm
  (outExpOption,outSource,inlined) := match inExpOption
    local
      DAE.Exp exp;
      DAE.ElementSource source;
      Boolean b;
    case NONE() then (NONE(),inSource,false);
    case SOME(exp)
      algorithm
        (exp,source,b,_) := inlineExp(exp,inElementList,inSource);
      then
        (SOME(exp),source,b);
  end match;
end inlineExpOpt;

public function inlineExp "
function: inlineExp
  inlines calls in a DAE.Exp"
  input DAE.Exp inExp;
  input Functiontuple inElementList;
  input DAE.ElementSource inSource;
  output DAE.Exp outExp;
  output DAE.ElementSource outSource;
  output Boolean inlined;
  output list<DAE.Statement> assrtLstOut;
algorithm
  (outExp,outSource,inlined,assrtLstOut) := match inExp
    local
      DAE.Exp e_1,e_2;
      DAE.ElementSource source;
      list<DAE.Statement> assrtLst;
      Boolean b;

    // never inline WILD!
    case DAE.CREF(componentRef = DAE.WILD()) then (inExp,inSource,false,{});

    else
      algorithm
        try
          (e_1,assrtLst) := Expression.traverseExpBottomUp(inExp,function inlineCall(fns=inElementList),{});
          false := referenceEq(inExp, e_1);
          if Flags.isSet(Flags.INFO_XML_OPERATIONS) then
            source := ElementSource.addSymbolicTransformation(inSource,DAE.OP_INLINE(DAE.PARTIAL_EQUATION(inExp),DAE.PARTIAL_EQUATION(e_1)));
            (DAE.PARTIAL_EQUATION(e_2),source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(e_1), source);
          else
            e_2 := ExpressionSimplify.simplify(e_1);
            source := inSource;
          end if;
          b := true;
        else
          (e_2,source,b,assrtLst) := (inExp,inSource,false,{});
        end try;
      then
        (e_2,source,b,assrtLst);
  end match;
end inlineExp;

public function forceInlineExp "
function: inlineExp
  inlines calls in an DAE.Exp"
  input DAE.Exp inExp;
  input Functiontuple inElementList;
  input DAE.ElementSource inSource;
  input CevalConstFunc cevalConst;
  output DAE.Exp outExp;
  output DAE.ElementSource outSource;
  output Boolean inlineperformed;
  partial function CevalConstFunc
    input DAE.Exp exp;
    input AvlTreePathFunction.Tree functions;
    output DAE.Exp oexp;
  end CevalConstFunc;
algorithm
  (outExp,outSource,inlineperformed) := match (inExp,inElementList,inSource)
    local
      Functiontuple fns;
      DAE.Exp e,e_1;
      DAE.ElementSource source;
      AvlTreePathFunction.Tree functionTree;
      Boolean b;
    case (e,(SOME(functionTree),_),source)
      guard
        Expression.isConst(inExp)
      algorithm
        try
          e_1 := cevalConst(inExp, functionTree);
          source := ElementSource.addSymbolicTransformation(source,DAE.OP_INLINE(DAE.PARTIAL_EQUATION(e),DAE.PARTIAL_EQUATION(e_1)));
          b := true;
        else
          e_1 := inExp;
          source := inSource;
          b := false;
        end try;
      then (e_1,source,b);
    case (e,fns,source)
      algorithm
        (e_1,_) := Expression.traverseExpBottomUp(e,function forceInlineCall(fns=fns, visitedPaths=AvlSetPath.Tree.EMPTY()),{});
        b := not referenceEq(e, e_1);
        if b then
          source := ElementSource.addSymbolicTransformation(source,DAE.OP_INLINE(DAE.PARTIAL_EQUATION(e),DAE.PARTIAL_EQUATION(e_1)));
          (DAE.PARTIAL_EQUATION(e_1),source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(e_1), source);
        end if;
      then
        (e_1,source,b);
    else (inExp,inSource,false);
  end match;
end forceInlineExp;

public function inlineExps "
function: inlineExp
  inlines calls in an DAE.Exp"
  input list<DAE.Exp> inExps;
  input Functiontuple inElementList;
  input DAE.ElementSource inSource;
  output list<DAE.Exp> outExps;
  output DAE.ElementSource outSource;
  output Boolean inlined;
algorithm
  (outExps,outSource,inlined) := inlineExpsWork(inExps,inElementList,inSource,{},false);
end inlineExps;

protected function inlineExpsWork "
function: inlineExp
  inlines calls in an DAE.Exp"
  input list<DAE.Exp> inExps;
  input Functiontuple fns;
  input DAE.ElementSource inSource;
  input list<DAE.Exp> iAcc;
  input Boolean iInlined;
  output list<DAE.Exp> outExps;
  output DAE.ElementSource outSource;
  output Boolean oInlined;
algorithm
  (outExps,outSource,oInlined) := match inExps
    local
      DAE.Exp e;
      list<DAE.Exp> exps;
      DAE.ElementSource source;
      Boolean b;

    case {} then (listReverse(iAcc),inSource,iInlined);
    case e::exps
      algorithm
        (e,source,b,_) := inlineExp(e,fns,inSource);
        (exps,source,b) := inlineExpsWork(exps,fns,source,e::iAcc,b or iInlined);
      then
        (exps,source,b);
  end match;
end inlineExpsWork;

public function checkExpsTypeEquiv
"@author: adrpo
  check two types for equivalence"
  input DAE.Exp inExp1;
  input DAE.Exp inExp2;
  output Boolean bEquiv;
algorithm
  bEquiv := match inExp2
    local
      DAE.Type ty1,ty2;
      Boolean b;
    case _
      algorithm
        ty1 := Expression.typeof(inExp1);
        ty2 := Expression.typeof(inExp2);
        ty2 := Types.traverseType(ty2, -1, Types.makeExpDimensionsUnknown);
        b := Types.equivtypesOrRecordSubtypeOf(ty1,ty2);
      then b;
  end match;
end checkExpsTypeEquiv;

public function inlineCall
"replaces an inline call with the expression from the function"
  input output DAE.Exp exp;
  input output list<DAE.Statement> assrtLst;
  input Functiontuple fns;
algorithm
  () := match exp
    case DAE.CALL()
      algorithm
        (exp, assrtLst) := inlineCallWork(exp, assrtLst, fns);
      then ();
    else ();
  end match;
end inlineCall;

protected function inlineCallWork
  input output DAE.Exp exp;
  input output list<DAE.Statement> assrtLst;
  input Functiontuple fns;
algorithm
  (exp,assrtLst) := matchcontinue exp
    local
      list<DAE.Element> fn;
      Absyn.Path p;
      list<DAE.Exp> args;
      list<DAE.ComponentRef> crefs;
      list<tuple<DAE.ComponentRef, DAE.Exp>> argmap;
      list<DAE.ComponentRef> lst_cr;
      DAE.Exp newExp,newExp1, e1;
      DAE.InlineType inlineType;
      DAE.Statement assrt;
      HashTableCG.HashTable checkcr;
      list<DAE.Statement> stmts,assrtStmts;
      VarTransform.VariableReplacements repl;
      Boolean generateEvents;
      Option<SCode.Comment> comment;
      DAE.Type ty;
      DAE.Function func;

    // If we disable inlining by use of flags, we still inline builtin functions
    case DAE.CALL(attr=DAE.CALL_ATTR(inlineType=inlineType))
      algorithm
        false := Flags.isSet(Flags.INLINE_FUNCTIONS);
        false := valueEq(DAE.BUILTIN_EARLY_INLINE(), inlineType);
      then (exp,assrtLst);

    // remove empty calls entirely if they cannot have side effects
    case DAE.CALL(p,_,DAE.CALL_ATTR(ty=ty))
      algorithm
        // no return value?
        0 := Types.getDimensionProduct(ty);
        func := getFunction(p,fns);
        false := mayHaveSideEffects(func, fns);
        newExp := Expression.makeArray({}, ty, true);
      then (newExp, assrtLst);

    case e1 as DAE.CALL(p,args,DAE.CALL_ATTR(ty=ty,inlineType=inlineType))
      algorithm
        //true = DAEUtil.convertInlineTypeToBool(inlineType);
        true := checkInlineType(inlineType,fns);
        (fn,comment) := getFunctionBody(p,fns);
        (checkcr,repl) := getInlineHashTableVarTransform();
        // get inputs, body and output
        (crefs,lst_cr,stmts,repl) := getFunctionInputsOutputBody(fn, repl);
        // merge statements to one line
        (repl,assrtStmts) := mergeFunctionBody(stmts,repl,{});
        // depend on detection of assert or not
        if (listEmpty(assrtStmts)) then // no assert detected

          // output
          newExp := Expression.makeTuple(list( getReplacementCheckComplex(repl,cr,ty) for cr in lst_cr));
          newExp := inlineOutputSizes(newExp, lst_cr);
          // compare types
          true := checkExpsTypeEquiv(e1, newExp);
          // input map cref again function args
          argmap := List.zip(crefs,args);
          (checkcr,_) := getInlineHashTableVarTransform();
          (argmap,checkcr) := extendCrefRecords(argmap,checkcr);
          // add noEvent to avoid events as usually for functions
          // MSL 3.2.1 need GenerateEvents to disable this
          generateEvents := hasGenerateEventsAnnotation(comment);
          newExp := if not generateEvents then Expression.addNoEventToRelationsAndConds(newExp) else newExp;
          newExp := replaceArgsInExp(newExp,argmap,checkcr);
          newExp := setTsubTypesFromCall(newExp, ty);
          // for inlinecalls in functions
          (newExp1,assrtLst) := Expression.traverseExpBottomUp(newExp,function inlineCall(fns=fns),assrtLst);
        else // assert detected
          true := listLength(assrtStmts) == 1;
          assrt := listHead(assrtStmts);
          DAE.STMT_ASSERT() := assrt;
          //newExp = getReplacementCheckComplex(repl,cr,ty); // the function that replaces the output variable
          newExp := Expression.makeTuple(list( getReplacementCheckComplex(repl,cr,ty) for cr in lst_cr));
          newExp := inlineOutputSizes(newExp, lst_cr);
          // compare types
          true := checkExpsTypeEquiv(e1, newExp);
          argmap := List.zip(crefs,args);
          (argmap,checkcr) := extendCrefRecords(argmap,checkcr);
          // add noEvent to avoid events as usually for functions
          // MSL 3.2.1 need GenerateEvents to disable this
          generateEvents := hasGenerateEventsAnnotation(comment);
          newExp := if not generateEvents then Expression.addNoEventToRelationsAndConds(newExp) else newExp;
          newExp := replaceArgsInExp(newExp,argmap,checkcr);
          newExp := setTsubTypesFromCall(newExp, ty);
          assrt := inlineAssert(assrt,fns,argmap,checkcr);
          // for inlinecalls in functions
          (newExp1,assrtLst) := Expression.traverseExpBottomUp(newExp,function inlineCall(fns=fns),assrt::assrtLst);
        end if;
      then
        (newExp1,assrtLst);

    else (exp,assrtLst);

  end matchcontinue;
end inlineCallWork;

protected function setTsubTypesFromCall
"A function body (a, b) := f(x, xi) is inlined as (f(..)[1], f(..)[2]). The type
 of each TSUB is the type of the output variable inside the function, so its
 dimensions may refer to the function's inputs, e.g. Real[size(xi, 1)], which can
 not be evaluated in the calling model. Use the type of the inlined call instead,
 which is evaluated for the actual arguments (ticket #14185).
 If the body just passes all outputs of f through, the result is f(..) itself."
  input DAE.Exp inExp;
  input DAE.Type inCallType;
  output DAE.Exp outExp;
algorithm
  outExp := match (inExp, inCallType)
    local
      list<DAE.Exp> expLst;
      list<DAE.Type> types;
      DAE.Exp call;
      DAE.CallAttributes attr;
      Option<list<String>> names;

    // (f(..)[1], ..., f(..)[n]) with all outputs of f in order -> f(..)
    // keeps the output names of f, but uses the evaluated types of the call
    case (DAE.TUPLE(PR=expLst as DAE.TSUB(exp=call as DAE.CALL(attr=attr as DAE.CALL_ATTR(ty=DAE.T_TUPLE(names=names))))::_), DAE.T_TUPLE(types=types))
      guard isTsubTupleOfCall(expLst, call)
      algorithm
        attr.ty := DAE.T_TUPLE(types, names);
        call.attr := attr;
      then call;

    case (DAE.TUPLE(PR=expLst), DAE.T_TUPLE(types=types))
      guard listLength(expLst) == listLength(types)
      then DAE.TUPLE(list(setTsubType(e, t) threaded for e in expLst, t in types));

    case (DAE.TSUB(), _)
      then setTsubType(inExp, inCallType);

    else inExp;
  end match;
end setTsubTypesFromCall;

protected function isTsubTupleOfCall
"Returns true if inExpLst is {call[1], call[2], ..., call[n]} with all n outputs of call."
  input list<DAE.Exp> inExpLst;
  input DAE.Exp inCall;
  output Boolean b;
protected
  Integer i = 1;
  list<DAE.Type> types;
algorithm
  DAE.CALL(attr=DAE.CALL_ATTR(ty=DAE.T_TUPLE(types=types))) := inCall;
  b := listLength(inExpLst) == listLength(types);
  for e in inExpLst loop
    b := b and (match e
      case DAE.TSUB() then e.ix == i and ExpressionBasics.expEqual(e.exp, inCall);
      else false;
    end match);
    i := i + 1;
  end for;
end isTsubTupleOfCall;

protected function setTsubType
  input DAE.Exp inExp;
  input DAE.Type inType;
  output DAE.Exp outExp;
algorithm
  outExp := match inExp
    case DAE.TSUB() then DAE.TSUB(inExp.exp, inExp.ix, inType);
    else inExp;
  end match;
end setTsubType;

protected function inlineAssert "inlines an assert.
author:Waurich TUD 2013-10"
  input DAE.Statement assrtIn;
  input Functiontuple fns;
  input list<tuple<DAE.ComponentRef, DAE.Exp>> argmap;
  input HashTableCG.HashTable checkcr;
  output DAE.Statement assrtOut;
protected
  DAE.ElementSource source;
  DAE.Exp cond, msg, level;
algorithm
  DAE.STMT_ASSERT(cond=cond, msg=msg, level=level, source=source) := assrtIn;
  cond := replaceArgsInExp(cond,argmap,checkcr);
  //print("ASSERT inlined: "+ExpressionBasics.printExpStr(cond)+"\n");
  msg := replaceArgsInExp(msg,argmap,checkcr);
  // These clear checkcr/repl and need to be performed last
  // (cond,_,_,_) := inlineExp(cond,fns,source);
  // (msg,_,_,_) := inlineExp(msg,fns,source);
  assrtOut := DAE.STMT_ASSERT(cond, msg, level, source);
end inlineAssert;


public function hasGenerateEventsAnnotation
  input Option<SCode.Comment> comment;
  output Boolean b;
algorithm
  b := match comment
    local
      SCode.Annotation anno;
    case SOME(SCode.COMMENT(annotation_=SOME(anno)))
      then
        SCodeUtil.hasBooleanNamedAnnotation(anno,"GenerateEvents");
    else false;
  end match;
end hasGenerateEventsAnnotation;

public function forceInlineCall
"replaces an inline call with the expression from the function"
  input output DAE.Exp exp;
  input output list<DAE.Statement> assrtLst;
  input Functiontuple fns;
  input AvlSetPath.Tree visitedPaths = AvlSetPath.EMPTY();
algorithm
  (exp,assrtLst) := matchcontinue exp
    local
      list<DAE.Element> fn;
      Absyn.Path p;
      list<DAE.Exp> args;
      list<DAE.ComponentRef> lst_cr;
      list<DAE.ComponentRef> crefs;
      list<tuple<DAE.ComponentRef, DAE.Exp>> argmap;
      DAE.Exp newExp,newExp1, e1;
      DAE.InlineType inlineType;
      HashTableCG.HashTable checkcr;
      list<DAE.Statement> stmts;
      VarTransform.VariableReplacements repl;
      Boolean generateEvents;
      Option<SCode.Comment> comment;

    case e1 as DAE.CALL(p,args,DAE.CALL_ATTR(inlineType=inlineType)) guard not AvlSetPath.hasKey(visitedPaths, p)
      algorithm
        true := checkInlineType(inlineType,fns);
        (fn,comment) := getFunctionBody(p,fns);
        (checkcr,repl) := getInlineHashTableVarTransform();
        // get inputs, body and output
        (crefs,lst_cr,stmts,repl) := getFunctionInputsOutputBody(fn,repl);
        // merge statements to one line
        (repl,_) := mergeFunctionBody(stmts,repl,{});
        //newExp = VarTransform.getReplacement(repl,cr);
        newExp := Expression.makeTuple(list( VarTransform.getReplacement(repl,cr) for cr in lst_cr));
        newExp := inlineOutputSizes(newExp, lst_cr);
        // compare types
        true := checkExpsTypeEquiv(e1, newExp);
        argmap := List.zip(crefs,args);
        (argmap,checkcr) := extendCrefRecords(argmap,checkcr);
        // add noEvent to avoid events as usually for functions
        // MSL 3.2.1 need GenerateEvents to disable this
        generateEvents := hasGenerateEventsAnnotation(comment);
        newExp := if not generateEvents then Expression.addNoEventToRelationsAndConds(newExp) else newExp;
        newExp := replaceArgsInExp(newExp,argmap,checkcr);
        // for inlinecalls in functions
        (newExp1,assrtLst) := Expression.traverseExpBottomUp(newExp,function forceInlineCall(fns=fns,visitedPaths=AvlSetPath.add(visitedPaths, p)),assrtLst);
      then (newExp1,assrtLst);

    else (exp,assrtLst);
  end matchcontinue;
end forceInlineCall;

protected function mergeFunctionBody
  input list<DAE.Statement> iStmts;
  input VarTransform.VariableReplacements iRepl;
  input list<DAE.Statement> assertStmtsIn;
  output VarTransform.VariableReplacements oRepl;
  output list<DAE.Statement> assertStmtsOut;
algorithm
  (oRepl,assertStmtsOut) := match iStmts
    local
      list<DAE.Statement> stmts;
      VarTransform.VariableReplacements repl;
      DAE.ComponentRef cr, cr1, cr2;
      DAE.ElementSource source;
      DAE.Exp exp, exp1, exp2;
      DAE.Statement stmt;
      list<DAE.Exp> explst;
      list<DAE.Statement> assertStmts;
    case {} then (iRepl,assertStmtsIn);
    case DAE.STMT_ASSIGN(exp1 = DAE.CREF(componentRef = cr), exp = exp)::stmts
      algorithm
        (exp,_) := VarTransform.replaceExp(exp,iRepl,NONE());
        repl := addAssignment(iRepl,cr,exp);
        (repl,assertStmts) := mergeFunctionBody(stmts,repl,assertStmtsIn);
      then
        (repl,assertStmts);
    case DAE.STMT_ASSIGN_ARR(lhs = DAE.CREF(componentRef = cr), exp = exp)::stmts
      algorithm
        (exp,_) := VarTransform.replaceExp(exp,iRepl,NONE());
        repl := addAssignment(iRepl,cr,exp);
        (repl,assertStmts) := mergeFunctionBody(stmts,repl,assertStmtsIn);
      then
        (repl,assertStmts);
    case DAE.STMT_TUPLE_ASSIGN(expExpLst = explst, exp = exp)::stmts
      algorithm
        (exp,_) := VarTransform.replaceExp(exp,iRepl,NONE());
        repl := addTplAssignToRepl(explst,1,exp,iRepl);
        (repl,assertStmts) := mergeFunctionBody(stmts,repl,assertStmtsIn);
      then
        (repl,assertStmts);
    case DAE.STMT_ASSERT(cond = exp, msg = exp1, level = exp2, source = source)::stmts
      algorithm
        (exp,_) := VarTransform.replaceExp(exp,iRepl,NONE());
        (exp1,_) := VarTransform.replaceExp(exp1,iRepl,NONE());
        (exp2,_) := VarTransform.replaceExp(exp2,iRepl,NONE());
        stmt := DAE.STMT_ASSERT(exp,exp1,exp2,source);
        (repl,assertStmts) := mergeFunctionBody(stmts,iRepl,stmt::assertStmtsIn);
      then
        (repl,assertStmts);
    // if a then x := b; else x := c; end if; => x := if a then b else c;
    case DAE.STMT_IF(exp = exp,
           statementLst = {DAE.STMT_ASSIGN(exp1 = DAE.CREF(componentRef = cr1), exp = exp1)},
           else_=DAE.ELSE(statementLst={DAE.STMT_ASSIGN(exp1 = DAE.CREF(componentRef = cr2), exp = exp2)}))::stmts
      guard ComponentReferenceBasics.crefEqual(cr1, cr2)
      algorithm
        (exp,_) := VarTransform.replaceExp(exp,iRepl,NONE());
        (exp1,_) := VarTransform.replaceExp(exp1,iRepl,NONE());
        (exp2,_) := VarTransform.replaceExp(exp2,iRepl,NONE());
        repl := addAssignment(iRepl,cr1,DAE.IFEXP(exp,exp1,exp2));
        (repl,assertStmts) := mergeFunctionBody(stmts,repl,assertStmtsIn);
      then (repl,assertStmts);

    case DAE.STMT_IF(exp = exp,
           statementLst = {DAE.STMT_ASSIGN_ARR(lhs = DAE.CREF(componentRef = cr1), exp = exp1)},
           else_=DAE.ELSE(statementLst={DAE.STMT_ASSIGN_ARR(lhs = DAE.CREF(componentRef = cr2), exp = exp2)}))::stmts
      guard ComponentReferenceBasics.crefEqual(cr1, cr2)
      algorithm
        (exp,_) := VarTransform.replaceExp(exp,iRepl,NONE());
        (exp1,_) := VarTransform.replaceExp(exp1,iRepl,NONE());
        (exp2,_) := VarTransform.replaceExp(exp2,iRepl,NONE());
        repl := addAssignment(iRepl,cr1,DAE.IFEXP(exp,exp1,exp2));
        (repl,assertStmts) := mergeFunctionBody(stmts,repl,assertStmtsIn);
      then (repl,assertStmts);

  end match;
end mergeFunctionBody;

protected function addAssignment
  "Adds the value of an assigned variable. The replacements only know whole
   names, so this fails if both a variable and a part of it are assigned."
  input VarTransform.VariableReplacements iRepl;
  input DAE.ComponentRef cr;
  input DAE.Exp exp;
  output VarTransform.VariableReplacements oRepl;
protected
  HashTable2.HashTable ht;
  Boolean scalar;
algorithm
  scalar := match cr
    case DAE.CREF_IDENT(subscriptLst = {}) then not (Expression.isArrayType(cr.identType) or Expression.isRecordType(cr.identType));
    else false;
  end match;

  if not scalar then
    VarTransform.REPLACEMENTS(hashTable = ht) := iRepl;
    for other in BaseHashTable.hashTableKeyList(ht) loop
      if ComponentReferenceBasics.crefPrefixOf(other, cr) or ComponentReferenceBasics.crefPrefixOf(cr, other) then
        true := ComponentReferenceBasics.crefEqual(cr, other);
      end if;
    end for;
  end if;
  oRepl := VarTransform.addReplacementNoTransitive(iRepl, cr, exp);
end addAssignment;

protected function addTplAssignToRepl
  input list<DAE.Exp> explst;
  input Integer indx;
  input DAE.Exp iExp;
  input VarTransform.VariableReplacements iRepl;
  output VarTransform.VariableReplacements oRepl;
algorithm
  oRepl := match explst
    local
      VarTransform.VariableReplacements repl;
      DAE.ComponentRef cr;
      DAE.Exp exp;
      list<DAE.Exp> rest;
      DAE.Type tp;
    case {} then iRepl;
    case DAE.CREF(componentRef = cr,ty=tp)::rest
      algorithm
        exp := DAE.TSUB(iExp,indx,tp);
        repl := addAssignment(iRepl,cr,exp);
      then
        addTplAssignToRepl(rest,indx+1,iExp,repl);
  end match;
end addTplAssignToRepl;

protected function getFunctionInputsOutputBody
  input list<DAE.Element> fn;
  input VarTransform.VariableReplacements iRepl;
  output list<DAE.ComponentRef> oInputs = {};
  output list<DAE.ComponentRef> oOutputs = {};
  output list<DAE.Statement> oBody = {};
  output VarTransform.VariableReplacements oRepl = iRepl;
protected
  DAE.Element elt;
  DAE.ComponentRef cr;
  Option<DAE.Exp> binding;
  DAE.Type tp;
  list<DAE.Statement> st;

algorithm
  for elt in fn loop
   () := match elt

     case DAE.VAR(componentRef=cr,direction=DAE.INPUT())
         algorithm
           oInputs := cr::oInputs;
         then ();

    case DAE.VAR(componentRef=cr,direction=DAE.OUTPUT(), binding=binding)
      algorithm
        binding := makeComplexBinding(binding, elt.ty);
        oRepl := addOptBindingReplacements(cr,binding,oRepl);
        oOutputs := cr :: oOutputs;
       then ();

    case DAE.VAR(componentRef=cr,protection=DAE.PROTECTED(),binding=binding)
      algorithm
        // use type of cref, since var type is different
        // and has no hint on array or record type
        tp := ComponentReference.crefTypeFull(cr);
        false := Expression.isArrayType(tp);
        false := Expression.isRecordType(tp);
        oRepl := addOptBindingReplacements(cr,binding,oRepl);
      then
        ();

    case DAE.ALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(st))
      algorithm
        oBody := List.append_reverse(st, oBody);
      then
        ();

    case _
      algorithm
        Error.addInternalError("Unknown element: " + DAEDump.dumpElementsStr({elt}), sourceInfo());
      then fail();
    end match;


  end for;

  oInputs := listReverse(oInputs);
  oOutputs := listReverse(oOutputs);
  oBody := listReverse(oBody);

end getFunctionInputsOutputBody;

protected function inlineOutputSizes
  "Replaces size(y, i) of an output y by the declared dimension. Fails if the
   expression still depends on an output, which exists only in the function."
  input output DAE.Exp exp;
  input list<DAE.ComponentRef> outputs;
algorithm
  exp := Expression.traverseExpBottomUp(exp, inlineOutputSize, outputs);
  for cr in Expression.getAllCrefs(exp) loop
    false := isOutputCref(cr, outputs);
  end for;
end inlineOutputSizes;

protected function inlineOutputSize
  input output DAE.Exp exp;
  input output list<DAE.ComponentRef> outputs;
algorithm
  exp := match exp
    local
      DAE.ComponentRef cr;
      DAE.Type ty;
      Integer i;
    case DAE.SIZE(exp = DAE.CREF(componentRef = cr as DAE.CREF_IDENT(subscriptLst = {}), ty = ty), sz = SOME(DAE.ICONST(i)))
      guard isOutputCref(cr, outputs)
      then Expression.dimensionSizeExp(listGet(Expression.arrayDimension(ty), i));
    else exp;
  end match;
end inlineOutputSize;

protected function isOutputCref
  input DAE.ComponentRef cref;
  input list<DAE.ComponentRef> outputs;
  output Boolean b = false;
protected
  String id = ComponentReferenceBasics.crefFirstIdent(cref);
algorithm
  for cr in outputs loop
    b := stringEq(id, ComponentReferenceBasics.crefFirstIdent(cr));
    if b then
      return;
    end if;
  end for;
end isOutputCref;

function makeComplexBinding
  "Creates a record binding from the given type if the given binding is empty."
  input output Option<DAE.Exp> binding;
  input DAE.Type ty;
algorithm
  binding := match (binding, ty)
    local
      list<DAE.Exp> expl;
      list<String> strl;
      DAE.Exp exp;

    case (NONE(), DAE.Type.T_COMPLEX())
      algorithm
        expl := {};
        strl := {};

        for var in listReverse(ty.varLst) loop
          () := match var
            case DAE.Var.TYPES_VAR(binding = DAE.Binding.EQBOUND(exp = exp))
              algorithm
                expl := exp :: expl;
                strl := var.name :: strl;
              then
                ();

            else
              algorithm
                return;
              then
                ();
          end match;
        end for;

      then
        SOME(DAE.Exp.RECORD(ClassInfUtil.getStateName(ty.complexClassType), expl, strl, ty));

    else binding;
  end match;
end makeComplexBinding;

protected function addOptBindingReplacements
  input DAE.ComponentRef cr;
  input Option<DAE.Exp> binding;
  input VarTransform.VariableReplacements iRepl;
  output VarTransform.VariableReplacements oRepl;
algorithm
  oRepl := match binding
    local
      DAE.Exp e;
    case SOME(e) then addReplacement(cr, e, iRepl);
    case NONE() then iRepl;
  end match;
end addOptBindingReplacements;

protected function addReplacement
  input DAE.ComponentRef iCr;
  input DAE.Exp iExp;
  input VarTransform.VariableReplacements iRepl;
  output VarTransform.VariableReplacements oRepl;
algorithm
  oRepl := match iCr
    local
    case DAE.CREF_IDENT()
      then VarTransform.addReplacement(iRepl, iCr, iExp);
    else fail();
  end match;
end addReplacement;

public function checkInlineType "
Author: Frenkel TUD, 2010-05"
  input DAE.InlineType inIT;
  input Functiontuple fns;
  output Boolean outb;
algorithm
  outb := match(inIT,fns)
    local
      DAE.InlineType it;
      list<DAE.InlineType> itlst;
      Boolean b;
    case (it,(_,itlst))
      algorithm
       b := listMember(it,itlst);
      then b;
    else false;
  end match;
end checkInlineType;

// TODO: mahge: This needs to be rewritten completely.
public function extendCrefRecords
"extends crefs from records"
  input list<tuple<DAE.ComponentRef, DAE.Exp>> inArgmap;
  input HashTableCG.HashTable inCheckCr;
  output list<tuple<DAE.ComponentRef, DAE.Exp>> outArgmap;
  output HashTableCG.HashTable outCheckCr;
algorithm
  (outArgmap,outCheckCr) := matchcontinue(inArgmap,inCheckCr)
    local
      HashTableCG.HashTable ht,ht1,ht2,ht3;
      list<tuple<DAE.ComponentRef, DAE.Exp>> res,res1,res2,new,new1;
      DAE.ComponentRef c,cref;
      DAE.Exp e;
      list<DAE.Var> varLst;
      list<DAE.Exp> expl;
      list<DAE.ComponentRef> crlst;
      list<tuple<DAE.ComponentRef,DAE.ComponentRef>> creftpllst;
      Absyn.Path rpath;
    case ({},ht) then ({},ht);
      /* All elements of the record have correct type already. No cast needed. */
    case((c,(DAE.CAST(exp=e,ty=DAE.T_COMPLEX())))::res,ht)
      algorithm
        (new1,ht1) := extendCrefRecords((c,e)::res,ht);
      then (new1,ht1);
    case((c,e as (DAE.CREF(componentRef = cref,ty=DAE.T_COMPLEX(varLst=varLst))))::res,ht)
      algorithm
        (res1,ht1) := extendCrefRecords(res,ht);
        new := List.map2(varLst,extendCrefRecords1,c,cref);
        (new1,ht2) := extendCrefRecords(new,ht1);
        res2 := listAppend(new1,res1);
      then ((c,e)::res2,ht2);
    /* cause of an error somewhere the type of the expression CREF is not equal to the componentreference type
       this case is needed. */
    case((c,e as (DAE.CREF(componentRef = cref)))::res,ht)
      algorithm
        DAE.T_COMPLEX(varLst=varLst) := ComponentReference.crefLastType(cref);
        (res1,ht1) := extendCrefRecords(res,ht);
        new := List.map2(varLst,extendCrefRecords1,c,cref);
        (new1,ht2) := extendCrefRecords(new,ht1);
        res2 := listAppend(new1,res1);
      then ((c,e)::res2,ht2);
    // If the call is to a record constructor then "extend the cref and inline" them
    case((c,e as (DAE.CALL(expLst = expl,attr=DAE.CALL_ATTR(ty=DAE.T_COMPLEX(complexClassType=ClassInf.RECORD(rpath), varLst=varLst)))))::res,ht)
      guard AbsynUtil.pathEqual(e.path,rpath)
      algorithm
        (res1,ht1) := extendCrefRecords(res,ht);
        crlst := List.map1(varLst,extendCrefRecords2,c);
        new := List.zip(crlst,expl);
        (new1,ht2) := extendCrefRecords(new,ht1);
        res2 := listAppend(new1,res1);
      then ((c,e)::res2,ht2);
    case((c,e as (DAE.RECORD(exps = expl,ty=DAE.T_COMPLEX(varLst=varLst))))::res,ht)
      algorithm
        (res1,ht1) := extendCrefRecords(res,ht);
        crlst := List.map1(varLst,extendCrefRecords2,c);
        new := List.zip(crlst,expl);
        (new1,ht2) := extendCrefRecords(new,ht1);
        res2 := listAppend(new1,res1);
      then ((c,e)::res2,ht2);
    case((c,e)::res,ht)
      algorithm
        DAE.T_COMPLEX(varLst=varLst) := Expression.typeof(e);
        crlst := List.map1(varLst,extendCrefRecords2,c);
        creftpllst := List.map1(crlst,Util.makeTuple,c);
        ht1 := List.fold(creftpllst,BaseHashTable.add,ht);
        ht2 := getCheckCref(crlst,ht1);
        (res1,ht3) := extendCrefRecords(res,ht2);
      then ((c,e)::res1,ht3);
    case((c,e)::res,ht)
      algorithm
        (res1,ht1) := extendCrefRecords(res,ht);
      then ((c,e)::res1,ht1);
  end matchcontinue;
end extendCrefRecords;

protected function getCheckCref
  input list<DAE.ComponentRef> inCrefs;
  input HashTableCG.HashTable inCheckCr;
  output HashTableCG.HashTable outCheckCr;
algorithm
  outCheckCr := matchcontinue(inCrefs,inCheckCr)
    local
      HashTableCG.HashTable ht,ht1,ht2,ht3;
      list<DAE.ComponentRef> rest,crlst;
      DAE.ComponentRef cr;
      list<DAE.Var> varLst;
      list<tuple<DAE.ComponentRef,DAE.ComponentRef>> creftpllst;
      case ({},ht)
        then ht;
    case (cr::rest,ht)
      algorithm
        DAE.T_COMPLEX(varLst=varLst) := ComponentReference.crefLastType(cr);
        crlst := List.map1(varLst,extendCrefRecords2,cr);
        ht1 := getCheckCref(crlst,ht);
        creftpllst := List.map1(crlst,Util.makeTuple,cr);
        ht2 := List.fold(creftpllst,BaseHashTable.add,ht1);
        ht3 := getCheckCref(rest,ht2);
      then
        ht3;
    case (_::rest,ht)
      algorithm
        ht1 := getCheckCref(rest,ht);
      then
        ht1;
   end matchcontinue;
end getCheckCref;

protected function extendCrefRecords1
"helper for extendCrefRecords"
  input DAE.Var ev;
  input DAE.ComponentRef c;
  input DAE.ComponentRef e;
  output tuple<DAE.ComponentRef, DAE.Exp> outArg;
algorithm
  outArg := matchcontinue ev
    local
      DAE.Type tp;
      String name;
      DAE.ComponentRef c1,e1;
      DAE.Exp exp;

    case DAE.TYPES_VAR(name=name,ty=tp)
      algorithm
        c1 := ComponentReference.crefPrependIdent(c,name,{},tp);
        e1 := ComponentReference.crefPrependIdent(e,name,{},tp);
        exp := Expression.makeCrefExp(e1,tp);
      then ((c1,exp));
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("Inline.extendCrefRecords1 failed\n");
      then
        fail();
  end matchcontinue;
end extendCrefRecords1;

protected function extendCrefRecords2
"helper for extendCrefRecords"
  input DAE.Var ev;
  input DAE.ComponentRef c;
  output DAE.ComponentRef outArg;
algorithm
  outArg := matchcontinue ev
    local
      DAE.Type tp;
      String name;
      DAE.ComponentRef c1;

    case DAE.TYPES_VAR(name=name,ty=tp)
      algorithm
        c1 := ComponentReference.crefPrependIdent(c,name,{},tp);
      then c1;
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("Inline.extendCrefRecords2 failed\n");
      then
        fail();
  end matchcontinue;
end extendCrefRecords2;

public function getFunctionBody
"returns the body of a function"
  input Absyn.Path p;
  input Functiontuple fns;
  output list<DAE.Element> outfn;
  output Option<SCode.Comment> oComment;
algorithm
  (outfn,oComment) := matchcontinue fns
    local
      list<DAE.Element> body;
      AvlTreePathFunction.Tree ftree;
      Option<SCode.Comment> comment;
    case (SOME(ftree),_)
      algorithm
        SOME(DAE.FUNCTION( functions = DAE.FUNCTION_DEF(body = body)::_,comment=comment)) := AvlTreePathFunction.get(ftree,p);
      then (body,comment);
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("Inline.getFunctionBody failed for function: " + AbsynUtil.pathString(p));
        // Error.addMessage(Error.INTERNAL_ERROR, {"Inline.getFunctionBody failed"});
      then
        fail();
  end matchcontinue;
end getFunctionBody;


public function getFunction
"returns the function"
  input Absyn.Path p;
  input Functiontuple fns;
  output DAE.Function func;
algorithm
  func := matchcontinue fns
    local
      AvlTreePathFunction.Tree ftree;
    case (SOME(ftree),_)
      algorithm
        SOME(func) := AvlTreePathFunction.get(ftree,p);
      then func;
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("Inline.getFunction failed for function: " + AbsynUtil.pathString(p));
      then
        fail();
  end matchcontinue;
end getFunction;

protected function mayHaveSideEffects
  "Returns true if a call of the function can do more than return its outputs:
   if it is impure or external, or if it can call assert or terminate, also
   through other functions."
  input DAE.Function func;
  input Functiontuple fns;
  output Boolean res;
protected
  Boolean cyclic;
  Pointer<DAE.SideEffects> side_effects;
algorithm
  (res, cyclic) := analyseSideEffects(func, fns);

  // All the functions that this function reaches have been analysed now.
  if cyclic and not res then
    () := match func
      case DAE.FUNCTION(sideEffects = side_effects)
        algorithm
          Pointer.update(side_effects, DAE.SideEffects.ABSENT);
        then
          ();
      else ();
    end match;
  end if;
end mayHaveSideEffects;

protected function analyseSideEffects
  input DAE.Function func;
  input Functiontuple fns;
  output Boolean res;
  output Boolean cyclic "The result assumes that the functions still being
    analysed have no side effects, so a result without side effects is not final.";
protected
  Pointer<DAE.SideEffects> side_effects;
  list<DAE.Element> body;
algorithm
  (res, cyclic) := match func
    case DAE.FUNCTION(sideEffects = side_effects)
      algorithm
        (res, cyclic) := match Pointer.access(side_effects)
          case DAE.SideEffects.ABSENT then (false, false);
          case DAE.SideEffects.POSSIBLE then (true, false);
          case DAE.SideEffects.PENDING then (false, true);
          else
            algorithm
              Pointer.update(side_effects, DAE.SideEffects.PENDING);

              try
                (res, cyclic) := match func
                  case DAE.FUNCTION(isImpure = false, functions = DAE.FUNCTION_DEF(body = body) :: _)
                    then bodySideEffects(body, fns);
                  else (true, false);
                end match;
              else
                (res, cyclic) := (true, false);
              end try;

              Pointer.update(side_effects, if res then DAE.SideEffects.POSSIBLE
                elseif cyclic then DAE.SideEffects.UNKNOWN else DAE.SideEffects.ABSENT);
            then
              (res, cyclic);
        end match;
      then
        (res, cyclic);

    case DAE.RECORD_CONSTRUCTOR() then (false, false);
    else (true, false);
  end match;
end analyseSideEffects;

protected function bodySideEffects
  input list<DAE.Element> body;
  input Functiontuple fns;
  output Boolean res = false;
  output Boolean cyclic = false;
protected
  list<DAE.Statement> stmts;
  DAE.Exp e;
  tuple<Boolean, Boolean> result = (false, false);
algorithm
  for el in body loop
    () := match el
      case DAE.ALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(stmts))
        algorithm
          (_, result) := DAEUtil.traverseDAEStmts(stmts, function stmtSideEffects(fns = fns), result);
        then
          ();

      case DAE.VAR(binding = SOME(e))
        algorithm
          (_, result) := Expression.traverseExpBottomUp(e, function callSideEffects(fns = fns), result);
        then
          ();

      else ();
    end match;

    (res, cyclic) := result;

    if res then
      return;
    end if;
  end for;
end bodySideEffects;

protected function stmtSideEffects
  input output DAE.Exp exp;
  input DAE.Statement stmt;
  input output tuple<Boolean, Boolean> result "(side effects, cyclic)";
  input Functiontuple fns;
algorithm
  if not Util.tuple21(result) then
    if DAEUtil.isStmtAssert(stmt) or DAEUtil.isStmtTerminate(stmt) then
      result := (true, false);
    else
      (_, result) := Expression.traverseExpBottomUp(exp, function callSideEffects(fns = fns), result);
    end if;
  end if;
end stmtSideEffects;

protected function callSideEffects
  input output DAE.Exp exp;
  input output tuple<Boolean, Boolean> result "(side effects, cyclic)";
  input Functiontuple fns;
protected
  Absyn.Path p;
  Boolean res, cyclic;
algorithm
  if not Util.tuple21(result) then
    () := match exp
      case DAE.CALL(attr = DAE.CALL_ATTR(builtin = true)) then ();

      case DAE.CALL(attr = DAE.CALL_ATTR(isFunctionPointerCall = true))
        algorithm
          result := (true, false);
        then
          ();

      case DAE.CALL(path = p)
        algorithm
          try
            (res, cyclic) := analyseSideEffects(getFunction(p, fns), fns);
          else
            (res, cyclic) := (true, false);
          end try;

          if res or cyclic then
            result := (res, cyclic or Util.tuple22(result));
          end if;
        then
          ();

      else ();
    end match;
  end if;
end callSideEffects;

protected function replaceArgsInExp
  "Replaces the function inputs in exp by the call's arguments, failing if
   that is not possible."
  input output DAE.Exp exp;
  input list<tuple<DAE.ComponentRef,DAE.Exp>> argmap;
  input HashTableCG.HashTable checkcr;
algorithm
  exp := Expression.expandLets(exp);
  (exp,(_,_,true,_)) := Expression.traverseExpBottomUp(exp,replaceArgs,(argmap,checkcr,true,newArgMemo()));
  exp := Expression.expandLets(exp);
end replaceArgsInExp;

public function newArgMemo
  output ArgMemo memo = UnorderedMap.new<DAE.Exp>(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);
end newArgMemo;

protected function getArgReplacement
  "The simplified argument expression for cref. Crefs without subscripts or
   with constant indices give the same result each time, so it is memoized."
  input list<tuple<DAE.ComponentRef,DAE.Exp>> argmap;
  input DAE.ComponentRef cref;
  input ArgMemo memo;
  output DAE.Exp exp;
protected
  Boolean cache = hasOnlyConstantIndices(cref);
  Option<DAE.Exp> oexp;
algorithm
  if cache then
    oexp := UnorderedMap.get(cref, memo);
    if isSome(oexp) then
      SOME(exp) := oexp;
      return;
    end if;
  end if;
  exp := getExpFromArgMap(argmap, cref);
  (exp, _) := ExpressionSimplify.simplify(exp);
  if cache then
    UnorderedMap.add(cref, exp, memo);
  end if;
end getArgReplacement;

protected function hasOnlyConstantIndices
  input DAE.ComponentRef cref;
  output Boolean b;
algorithm
  b := match cref
    case DAE.CREF_IDENT() then List.all(cref.subscriptLst, isConstantIndex);
    case DAE.CREF_QUAL() then List.all(cref.subscriptLst, isConstantIndex) and hasOnlyConstantIndices(cref.componentRef);
    else false;
  end match;
end hasOnlyConstantIndices;

protected function isConstantIndex
  input DAE.Subscript sub;
  output Boolean b;
algorithm
  b := match sub
    case DAE.INDEX(exp = DAE.ICONST()) then true;
    else false;
  end match;
end isConstantIndex;

public function replaceArgs
"finds DAE.CREF and replaces them with new exps if the cref is in the argmap"
  input DAE.Exp inExp;
  input ReplaceArgsTuple inTuple;
  output DAE.Exp outExp;
  output ReplaceArgsTuple outTuple;
algorithm
  (outExp,outTuple) := matchcontinue (inExp,inTuple)
    local
      DAE.ComponentRef cref, firstCref;
      list<tuple<DAE.ComponentRef, DAE.Exp>> argmap;
      DAE.Exp e;
      Absyn.Path path;
      list<DAE.Exp> expLst;
      DAE.Type ty;
      DAE.CallAttributes attr;
      DAE.Dimensions dims, dims2;
      HashTableCG.HashTable checkcr;
      ArgMemo memo;

    case (DAE.CREF(componentRef = cref),(argmap,_,true,memo))
      then (getArgReplacement(argmap,cref,memo),inTuple);

    case (DAE.CREF(componentRef = cref),(argmap,checkcr,true,memo))
      guard
        BaseHashTable.hasKey(ComponentReferenceBasics.crefFirstCref(cref),checkcr)
      then (inExp,(argmap,checkcr,false,memo));

    case (DAE.CREF(componentRef = cref),(argmap,_,true,_))
      algorithm
        firstCref := ComponentReferenceBasics.crefFirstCref(cref);
        {} := ComponentReferenceBasics.crefSubs(firstCref);
        e := getExpFromArgMap(argmap,firstCref);
        while not ComponentReference.crefIsIdent(cref) loop
          cref := ComponentReference.crefRest(cref);
          {} := ComponentReferenceBasics.crefSubs(cref);
          e := DAE.RSUB(e, -1, ComponentReferenceBasics.crefFirstIdent(cref), ComponentReference.crefType(cref));
        end while;
      then (e,inTuple);

    case (DAE.CREF(componentRef = cref),(argmap,checkcr,true,memo))
      algorithm
        getExpFromArgMap(argmap,ComponentReference.crefStripSubs(ComponentReferenceBasics.crefFirstCref(cref)));
        // We have something like v[i].re and v is in the inputs... So we fail to inline.
      then (inExp,(argmap,checkcr,false,memo));

    case (e as DAE.CALL(path=path,attr=DAE.CALL_ATTR(isFunctionPointerCall=true)),(argmap,_,true,_))
      algorithm
        e := replaceCalledFunction(e, getExpFromArgMap(argmap,ComponentReference.pathToCref(path)), inTuple);
      then (e,inTuple);

    case (DAE.CALL(path=path,attr=DAE.CALL_ATTR(isFunctionPointerCall=true)),(argmap,checkcr,true,memo))
      algorithm
        getExpFromArgMap(argmap,ComponentReference.pathToCref(path));
      then (inExp,(argmap,checkcr,false,memo));

    // The outputs of a replaced call are not boxed.
    case (e as DAE.TSUB(exp=DAE.CALL(attr=DAE.CALL_ATTR(isFunctionPointerCall=false)),ty=DAE.T_METABOXED()),_)
      algorithm
        e.ty := Types.unboxedType(e.ty);
      then (e,inTuple);

    case (DAE.UNBOX(exp=e),_)
      guard not Types.isBoxedType(Expression.typeof(e))
      algorithm
        (e,_) := ExpressionSimplify.simplify(e);
      then (e,inTuple);

    case (e as DAE.UNBOX(DAE.CALL(path,_,DAE.CALL_ATTR(builtin=false)),_),(argmap,checkcr,true,memo))
      algorithm
        cref := ComponentReference.pathToCref(path);
        true := BaseHashTable.hasKey(cref,checkcr);
      then (e,(argmap,checkcr,false,memo));

    // A partial application of an input can't be replaced, so keep the call.
    case (DAE.PARTEVALFUNCTION(path=path),(argmap,checkcr,true,memo))
      algorithm
        getExpFromArgMap(argmap,ComponentReference.pathToCref(path));
      then (inExp,(argmap,checkcr,false,memo));

    // TODO: Use the inlineType of the function reference!
    case (DAE.CALL(path,expLst,attr as DAE.CALL_ATTR(ty=DAE.T_ARRAY(ty,dims))),(_,_,true,_))
      algorithm
        dims2 := list(replaceArgsInDim(dim,inTuple) for dim in dims);
        false := List.allReferenceEq(dims,dims2);
        attr.ty := DAE.T_ARRAY(ty,dims2);
      then (DAE.CALL(path,expLst,attr),inTuple);

    else (inExp,inTuple);
  end matchcontinue;
end replaceArgs;

protected function replaceCalledFunction
  "Replaces the functional input that a call calls by its value. Fails if the
   value is not a function reference or a partial application."
  input output DAE.Exp call;
  input DAE.Exp value;
  input ReplaceArgsTuple inTuple;
protected
  Absyn.Path path;
  list<DAE.Exp> args, applied_args;
  list<DAE.FuncArg> free_args, all_args;
  DAE.CallAttributes attr;
  DAE.FunctionAttributes fn_attr;
algorithm
  DAE.CALL(expLst = args, attr = attr) := call;

  () := match value
    case DAE.CREF()
      algorithm
        path := ComponentReference.crefToPath(value.componentRef);
        attr.builtin := Expression.isBuiltinFunctionReference(value);
        attr.isFunctionPointerCall := match value.ty
          case DAE.T_FUNCTION_REFERENCE_FUNC() then false;
          else true;
        end match;
      then ();

    case DAE.PARTEVALFUNCTION(path = path, expList = applied_args,
        ty = DAE.T_FUNCTION_REFERENCE_VAR(functionType = DAE.T_FUNCTION(funcArg = free_args)),
        origType = DAE.T_FUNCTION_REFERENCE_VAR(functionType = DAE.T_FUNCTION(funcArg = all_args, functionAttributes = fn_attr)))
      algorithm
        args := mergeAppliedArgs(args, free_args, applied_args, all_args);
        attr.builtin := match fn_attr.isBuiltin
          case DAE.FUNCTION_BUILTIN() then true;
          else false;
        end match;
        attr.isFunctionPointerCall := fn_attr.isFunctionPointer;
      then ();
  end match;

  if not attr.isFunctionPointerCall then
    args := list(Expression.unboxExp(arg) for arg in args);
    attr.ty := match attr.ty
      local
        DAE.Type ty;
      case ty as DAE.T_TUPLE()
        algorithm
          ty.types := list(Types.unboxedType(t) for t in ty.types);
        then ty;
      else replaceArgsInDims(Types.unboxedType(attr.ty), inTuple);
    end match;
  end if;

  call := DAE.CALL(path, args, attr);
end replaceCalledFunction;

protected function mergeAppliedArgs
  "Merges the arguments of a call of a functional input with the arguments of the
   partial application that is its value."
  input list<DAE.Exp> callArgs;
  input list<DAE.FuncArg> freeArgs;
  input list<DAE.Exp> appliedArgs;
  input list<DAE.FuncArg> allArgs;
  output list<DAE.Exp> args = {};
protected
  list<DAE.Exp> call_args = callArgs, applied_args = appliedArgs;
  list<DAE.FuncArg> free_args = freeArgs;
  DAE.Exp arg;
algorithm
  for a in allArgs loop
    if not listEmpty(free_args) and stringEqual(funcArgName(listHead(free_args)), funcArgName(a)) then
      free_args := listRest(free_args);
      arg :: call_args := call_args;
    else
      arg :: applied_args := applied_args;
    end if;
    args := arg :: args;
  end for;
  args := listReverse(args);
end mergeAppliedArgs;

protected function funcArgName
  input DAE.FuncArg arg;
  output String name;
algorithm
  DAE.FUNCARG(name = name) := arg;
end funcArgName;

protected function replaceArgsInDims
  input output DAE.Type ty;
  input ReplaceArgsTuple inTuple;
algorithm
  () := match ty
    case DAE.T_ARRAY()
      algorithm
        ty.dims := list(replaceArgsInDim(d, inTuple) for d in ty.dims);
      then ();
    else ();
  end match;
end replaceArgsInDims;

protected function replaceArgsInDim
  "Replaces the function inputs in a dimension expression, or keeps the
   dimension if that is not possible."
  input DAE.Dimension dim;
  input ReplaceArgsTuple inTuple;
  output DAE.Dimension outDim = dim;
protected
  DAE.Exp exp;
  Boolean ok;
algorithm
  () := match dim
    case DAE.DIM_EXP()
      algorithm
        (exp,(_,_,ok,_)) := Expression.traverseExpBottomUp(dim.exp,replaceArgs,inTuple);
        if ok and not referenceEq(exp,dim.exp) then
          (exp,_) := ExpressionSimplify.simplify(exp);
          outDim := match exp
            case DAE.ICONST() then DAE.DIM_INTEGER(exp.integer);
            else DAE.DIM_EXP(exp);
          end match;
        end if;
      then ();
    else ();
  end match;
end replaceArgsInDim;

protected function getExpFromArgMap
"returns the exp from the given argmap with the given key"
  input list<tuple<DAE.ComponentRef, DAE.Exp>> inArgMap;
  input DAE.ComponentRef inComponentRef;
  output DAE.Exp outExp;
protected
  tuple<DAE.ComponentRef, DAE.Exp> arg;
  list<DAE.Subscript> subs;
  DAE.ComponentRef key,cref;
  DAE.Exp exp;
algorithm
  subs := ComponentReferenceBasics.crefSubs(inComponentRef);
  key := ComponentReference.crefStripSubs(inComponentRef);

  for arg in inArgMap loop
    (cref, exp) := arg;
    if ComponentReferenceBasics.crefEqual(cref,key) then
      try
        outExp := Expression.applyExpSubscripts(exp,subs);
      else
        continue;
      end try;
      return ;
    end if;
  end for;

  if  Flags.isSet(Flags.FAILTRACE) then
    Debug.traceln("Inline.getExpFromArgMap failed with empty argmap and cref: " + ComponentReferenceBasics.printComponentRefStr(inComponentRef));
  end if;
  fail();

end getExpFromArgMap;

public function simplifyAndForceInlineEquationExp "
  Takes a residual or equality equation, then
  simplifies, inlines and simplifies again
"
  input DAE.EquationExp inExp;
  input Functiontuple fns;
  input DAE.ElementSource inSource;
  output DAE.EquationExp exp;
  output DAE.ElementSource source;
algorithm
  (exp,source) := ExpressionSimplify.simplifyAddSymbolicOperation(inExp,inSource);
  (exp,source) := inlineEquationExp(exp,function forceInlineCall(fns=fns, visitedPaths=AvlSetPath.Tree.EMPTY()),source);
end simplifyAndForceInlineEquationExp;

public function inlineEquationExp "
  Takes a residual or equality equation, then
  simplifies, inlines and simplifies again
"
  input DAE.EquationExp inExp;
  input Func fn;
  input DAE.ElementSource inSource;
  output DAE.EquationExp outExp;
  output DAE.ElementSource source;
  partial function Func
    input DAE.Exp inExp;
    input list<DAE.Statement> inTuple;
    output DAE.Exp outExp;
    output list<DAE.Statement> outTuple;
  end Func;
  type Functiontuple = tuple<Option<AvlTreePathFunction.Tree>,list<DAE.InlineType>>;
algorithm
  (outExp,source) := match inExp
    local
      Boolean changed;
      DAE.Exp e,e_1,e1,e1_1,e2,e2_1;
      DAE.EquationExp eq2;
    case DAE.PARTIAL_EQUATION(e)
      algorithm
        (e_1,_) := Expression.traverseExpBottomUp(e,fn,{});
        changed := not referenceEq(e, e_1);
        eq2 := DAE.PARTIAL_EQUATION(e_1);
        source := ElementSource.condAddSymbolicTransformation(changed,inSource,DAE.OP_INLINE(inExp,eq2));
        (eq2,source) := ExpressionSimplify.condSimplifyAddSymbolicOperation(changed, eq2, source);
      then (eq2,source);
    case DAE.RESIDUAL_EXP(e)
      algorithm
        (e_1,_) := Expression.traverseExpBottomUp(e,fn,{});
        changed := not referenceEq(e, e_1);
        eq2 := DAE.RESIDUAL_EXP(e_1);
        source := ElementSource.condAddSymbolicTransformation(changed,inSource,DAE.OP_INLINE(inExp,eq2));
        (eq2,source) := ExpressionSimplify.condSimplifyAddSymbolicOperation(changed, eq2, source);
      then (eq2,source);
    case DAE.EQUALITY_EXPS(e1,e2)
      algorithm
        (e1_1,_) := Expression.traverseExpBottomUp(e1,fn,{});
        (e2_1,_) := Expression.traverseExpBottomUp(e2,fn,{});
        changed := not (referenceEq(e1, e1_1) and referenceEq(e2, e2_1));
        eq2 := DAE.EQUALITY_EXPS(e1_1,e2_1);
        source := ElementSource.condAddSymbolicTransformation(changed,inSource,DAE.OP_INLINE(inExp,eq2));
        (eq2,source) := ExpressionSimplify.condSimplifyAddSymbolicOperation(changed, eq2, source);
      then (eq2,source);
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"Inline.inlineEquationExp failed"});
      then fail();
  end match;
end inlineEquationExp;

protected function getReplacementCheckComplex
  input VarTransform.VariableReplacements repl;
  input DAE.ComponentRef cr;
  input DAE.Type ty;
  output DAE.Exp exp;
algorithm
  exp := matchcontinue ty
    local
      list<DAE.Var> vars;
      list<DAE.ComponentRef> crs;
      list<DAE.Exp> exps;
      Absyn.Path path;
    case _ then VarTransform.getReplacement(repl,cr);
    case DAE.T_COMPLEX(complexClassType=ClassInf.RECORD(path),varLst=vars)
      algorithm
        crs := List.map1(List.map(vars,TypesDump.getVarName),ComponentReference.appendStringCref,cr);
        exps := List.map1r(crs, VarTransform.getReplacement, repl);
      then DAE.CALL(path,exps,DAE.CALL_ATTR(ty,false,false,false,false,DAE.NO_INLINE()));
  end matchcontinue;

end getReplacementCheckComplex;

protected function getInlineHashTableVarTransform
  "Fresh tables: that is cheaper than clearing cached ones. They hold one
   function's variables, so the smallest size will do."
  output HashTableCG.HashTable ht = HashTableCG.emptyHashTableSized(BaseHashTable.lowBucketSize);
  output VarTransform.VariableReplacements repl = VarTransform.emptyReplacementsSized(BaseHashTable.lowBucketSize);
end getInlineHashTableVarTransform;

annotation(__OpenModelica_Interface="frontend_base");
end Inline;

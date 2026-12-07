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

encapsulated package Algorithm
"
  file:        Algorithm.mo
  package:     Algorithm
  description: Algorithm datatypes


  This file contains data types and functions for managing
  algorithm sections. The algorithms in the AST are analyzed by the `Inst\'
  module (Inst.mo) which uses this module to represent the algorithms. No
  processing of any kind, except for building the datastructure is
  done in this module.

  It is used primarily by Inst.mo which both provides its input data
  and uses its \"output\" data.

"

public import Absyn;
public import DAE;
public import SCode;

protected import ComponentReference;
protected import DAEUtil;
protected import Debug;
protected import ElementSource;
protected import Error;
protected import Expression;
protected import Flags;
protected import List;
import SCodeUtil;
protected import Types;
protected import TypesDump;
protected import Util;
protected import ExpressionBasics;

public function makeAssignment
"This function creates an `DAE.STMT_ASSIGN\' construct, and checks that the
  assignment is semantically valid, which means that the component
  being assigned is not constant, and that the types match.
  LS: Added call to getPropType and isPropAnyConst instead of
  having PROP in the rules. Otherwise rules must be repeated because of
  combinations with PROP_TUPLE"
  input DAE.Exp inExp1;
  input DAE.Properties inProperties2;
  input DAE.Exp inExp3;
  input DAE.Properties inProperties4;
  input DAE.Attributes inAttributes;
  input SCode.Initial initial_;
  input DAE.ElementSource source;
  output DAE.Statement outStatement;
algorithm
  outStatement := matchcontinue (inExp1, inProperties2, inExp3, inProperties4, inAttributes, initial_)
    local
      String lhs_str, rhs_str, lt_str, rt_str;
      DAE.Exp lhs, rhs;
      DAE.Properties lprop, rprop, lhprop, rhprop;
      DAE.ComponentRef cr;
      DAE.Type lt, rt;
      SourceInfo info;

    case ((DAE.CREF(componentRef=DAE.WILD())), _, rhs, _, _, _)
      then DAE.STMT_NORETCALL(rhs, source);

    // assign to parameter in algorithm okay if record
    case ((lhs as DAE.CREF(componentRef=cr)), lhprop, rhs, rhprop, _, SCode.NON_INITIAL())
      algorithm
        DAE.C_PARAM() := Types.propAnyConst(lhprop);
        true := ComponentReference.isRecord(cr);
        outStatement := makeAssignment2(lhs, lhprop, rhs, rhprop, source);
      then outStatement;

    // assign to parameter in algorithm produce error
    case (lhs, lprop, rhs, _, _, SCode.NON_INITIAL())
      algorithm
        DAE.C_PARAM() := Types.propAnyConst(lprop);
        lhs_str := ExpressionBasics.printExpStr(lhs);
        rhs_str := ExpressionBasics.printExpStr(rhs);
        Error.addSourceMessage(Error.ASSIGN_PARAM_ERROR, {lhs_str, rhs_str}, ElementSource.getElementSourceFileInfo(source));
      then
        fail();

    // assignment to a constant, report error
    case (lhs, _, _, _, DAE.ATTR(variability = SCode.CONST()), _)
      algorithm
        lhs_str := ExpressionBasics.printExpStr(lhs);
        Error.addSourceMessage(Error.ASSIGN_READONLY_ERROR, {"constant", lhs_str}, ElementSource.getElementSourceFileInfo(source));
      then
        fail();

    // assignment to parameter ok in initial algorithm
    case (lhs, lhprop, rhs, rhprop, _, SCode.INITIAL())
      algorithm
        DAE.C_PARAM() := Types.propAnyConst(lhprop);
        outStatement := makeAssignment2(lhs, lhprop, rhs, rhprop, source);
      then outStatement;

    case (lhs, lhprop, rhs, rhprop, DAE.ATTR(), _)
      algorithm
        DAE.C_VAR() := Types.propAnyConst(lhprop);
        outStatement := makeAssignment2(lhs, lhprop, rhs, rhprop, source);
      then outStatement;

    /* report an error */
    case (lhs, lprop, rhs, rprop, _, _)
      algorithm
        lt := Types.getPropType(lprop);
        rt := Types.getPropType(rprop);
        false := Types.equivtypes(lt, rt);
        lhs_str := ExpressionBasics.printExpStr(lhs);
        rhs_str := ExpressionBasics.printExpStr(rhs);
        lt_str := TypesDump.unparseTypeNoAttr(lt);
        rt_str := TypesDump.unparseTypeNoAttr(rt);
        info := ElementSource.getElementSourceFileInfo(source);
        Types.typeErrorSanityCheck(lt_str, rt_str, info);
        Error.addSourceMessage(Error.ASSIGN_TYPE_MISMATCH_ERROR,
          {lhs_str, rhs_str, lt_str, rt_str}, info);
      then
        fail();

     /* failing */
    case (lhs, _, rhs, _, _, _)
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("- Algorithm.makeAssignment failed");
        Debug.trace("    ");
        Debug.trace(ExpressionBasics.printExpStr(lhs));
        Debug.trace(" := ");
        Debug.traceln(ExpressionBasics.printExpStr(rhs));
      then
        fail();
  end matchcontinue;
end makeAssignment;

protected function makeAssignment2
"Help function to makeAssignment"
  input DAE.Exp lhs;
  input DAE.Properties lhprop;
  input DAE.Exp rhs;
  input DAE.Properties rhprop;
  input DAE.ElementSource source;
  output DAE.Statement outStatement;
algorithm
  outStatement := match lhs
    local
      DAE.Exp rhs_1, e3, e1;
      DAE.Type t, ty;

    case DAE.CREF() guard not Types.isPropArray(lhprop)
      algorithm
        rhs_1 := Types.matchProp(rhs, rhprop, lhprop, true);
        t := getPropExpType(lhprop);
        () := match rhs_1
          case DAE.CALL(attr=DAE.CALL_ATTR(builtin=true), path=Absyn.IDENT("listAppend"), expLst=(e1 as DAE.CREF())::_)
            guard ExpressionBasics.expEqual(lhs, e1)
            algorithm
              if Flags.isSet(Flags.LIST_REVERSE_WRONG_ORDER) and not max(SCodeUtil.commentHasBooleanNamedAnnotation(comment, "__OpenModelica_DisableListAppendWarning") for comment in ElementSource.getComments(source)) then
                Error.addSourceMessage(Error.LIST_REVERSE_WRONG_ORDER, {ExpressionBasics.printExpStr(e1)}, ElementSource.getElementSourceFileInfo(source));
                fail();
              end if;
            then ();
          else ();
        end match;
      then
        DAE.STMT_ASSIGN(t, lhs, rhs_1, source);
        /* TODO: Use this when we have fixed states in BackendDAE .lower(...)
        case (e1 as DAE.CALL(Absyn.IDENT("der"), {DAE.CREF(_, _)}, _, _, _), lhprop, rhs, rhprop)
      algorithm
        (rhs_1, _) = Types.matchProp(rhs, rhprop, lhprop);
        false = Types.isPropArray(lhprop);
        t = getPropExpType(lhprop);
      then
        DAE.STMT_ASSIGN(t, e1, rhs_1);
      */
    case DAE.CREF() // guard Types.isPropArray(lhprop)
      algorithm
        (rhs_1, _) := Types.matchProp(rhs, rhprop, lhprop, false /* Don't duplicate errors */);
        ty := Types.getPropType(lhprop);
        t := Types.simplifyType(ty);
      then
        DAE.STMT_ASSIGN_ARR(t, lhs, rhs_1, source);

    case e3 as DAE.ASUB(_, _)
      algorithm
        (rhs_1, _) := Types.matchProp(rhs, rhprop, lhprop, true);
        //false = Types.isPropArray(lhprop);
        t := getPropExpType(lhprop);
      then
        DAE.STMT_ASSIGN(t, e3, rhs_1, source);
  end match;
end makeAssignment2;

protected function getPropExpType "Returns the expression type for a given Properties by calling
  getTypeExpType. Used by makeAssignment."
  input DAE.Properties p;
  output DAE.Type t;
protected
  DAE.Type ty;
algorithm
  ty := Types.getPropType(p);
  t := Types.simplifyType(ty);
end getPropExpType;

public function makeIf "This function creates an `DAE.STMT_IF\' construct, checking that the types
  of the parts are correct. Else part is generated using the makeElse
  function."
  input DAE.Exp inExp;
  input DAE.Properties inProperties;
  input list<DAE.Statement> inTrueBranch;
  input list<tuple<DAE.Exp, DAE.Properties, list<DAE.Statement>>> inElseIfBranches;
  input list<DAE.Statement> inElseBranch;
  input DAE.ElementSource source;
  output list<DAE.Statement> outStatements;
algorithm
  outStatements :=
  matchcontinue (inExp, inProperties, inTrueBranch, inElseIfBranches, inElseBranch)
    local
      DAE.Else else_;
      DAE.Exp e;
      list<DAE.Statement> tb, fb;
      list<tuple<DAE.Exp, DAE.Properties, list<DAE.Statement>>> eib;
      String e_str, t_str;
      DAE.Type t;
      DAE.Properties prop;
    case (DAE.BCONST(true), _, tb, _, _)
      then tb;
    case (DAE.BCONST(false), _, _, {}, fb)
      then fb;
    case (DAE.BCONST(false), _, _, (e, prop, tb)::eib, fb)
      then makeIf(e, prop, tb, eib, fb, source);
    case (e, DAE.PROP(type_ = t), tb, eib, fb)
      algorithm
        (e, _) := Types.matchType(e, t, DAE.T_BOOL_DEFAULT, true);
        else_ := makeElse(eib, fb, source);
      then
        {DAE.STMT_IF(e, tb, else_, source)};
    case (e, DAE.PROP(type_ = t), _, _, _)
      algorithm
        e_str := ExpressionBasics.printExpStr(e);
        t_str := TypesDump.unparseTypeNoAttr(t);
        Error.addSourceMessage(Error.IF_CONDITION_TYPE_ERROR, {e_str, t_str}, ElementSource.getElementSourceFileInfo(source));
      then
        fail();
  end matchcontinue;
end makeIf;

public function optimizeIf
  "Every time we re-create/walk an if-statement, we optimize a bit :)"
  input DAE.Exp icond;
  input list<DAE.Statement> istmts;
  input DAE.Else iels;
  input DAE.ElementSource isource;
  output list<DAE.Statement> ostmts "can be empty or selected branch";
  output Boolean changed;
algorithm
  (ostmts,changed) := match (icond, istmts, iels, isource)
    local
      list<DAE.Statement> stmts;
      DAE.Else els;
      DAE.ElementSource source;
      DAE.Exp cond;

    case (DAE.BCONST(true), stmts, _, _) then (stmts,true);
    case (DAE.BCONST(false), _, DAE.NOELSE(), _) then ({},true);
    case (DAE.BCONST(false), _, DAE.ELSE(stmts), _) then (stmts,true);
    case (DAE.BCONST(false), _, DAE.ELSEIF(cond, stmts, els), source) algorithm (ostmts,_) := optimizeIf(cond, stmts, els, source); then (ostmts,true);
    else (DAE.STMT_IF(icond, istmts, iels, isource)::{},false);
  end match;
end optimizeIf;

public function optimizeElseIf
  "Every time we re-create/walk an if-statement, we optimize a bit :)"
  input DAE.Exp cond;
  input list<DAE.Statement> stmts;
  input DAE.Else els;
  output DAE.Else oelse;
algorithm
  oelse := match cond
    case DAE.BCONST(true) then DAE.ELSE(stmts);
    case DAE.BCONST(false) then els;
    else DAE.ELSEIF(cond, stmts, els);
  end match;
end optimizeElseIf;

protected function makeElse "This function creates the ELSE part of the DAE.STMT_IF and checks if is correct."
  input list<tuple<DAE.Exp, DAE.Properties, list<DAE.Statement>>> inTuple;
  input list<DAE.Statement> inStatementLst;
  input DAE.ElementSource inSource;
  output DAE.Else outElse;
algorithm
  outElse := matchcontinue(inTuple, inStatementLst)
    local
      list<DAE.Statement> fb, b;
      DAE.Else else_;
      DAE.Exp e;
      list<tuple<DAE.Exp, DAE.Properties, list<DAE.Statement>>> xs;
      String e_str, t_str;
      DAE.Type t;
      SourceInfo info;

    case ({}, {}) then DAE.NOELSE();  /* This removes empty else branches */
    case ({}, fb) then DAE.ELSE(fb);
    case (((DAE.BCONST(true), DAE.PROP(), b) :: _), _) then DAE.ELSE(b);
    case (((DAE.BCONST(false), DAE.PROP(), _) :: xs), fb) then makeElse(xs, fb, inSource);
    case (((e, DAE.PROP(type_ = t), b) :: xs), fb)
      algorithm
        (e, _) := Types.matchType(e, t, DAE.T_BOOL_DEFAULT, true);
        else_ := makeElse(xs, fb, inSource);
      then
        DAE.ELSEIF(e, b, else_);
    case (((e, DAE.PROP(type_ = t), _) :: _), _)
      algorithm
        e_str := ExpressionBasics.printExpStr(e);
        t_str := TypesDump.unparseTypeNoAttr(t);
        info := ElementSource.getElementSourceFileInfo(inSource);
        Error.addSourceMessage(Error.IF_CONDITION_TYPE_ERROR, {e_str, t_str}, info);
      then
        fail();
  end matchcontinue;
end makeElse;

public function getAllExps "
  This function goes through the Algorithm structure and finds all the
  expressions and returns them in a list
"
  input DAE.Algorithm inAlgorithm;
  output list<DAE.Exp> outExpExpLst;
algorithm
  outExpExpLst:=
  match inAlgorithm
    local
      list<DAE.Exp> exps;
      list<DAE.Statement> stmts;
    case DAE.ALGORITHM_STMTS(statementLst = stmts)
      algorithm
        exps := getAllExpsStmts(stmts);
      then
        exps;
  end match;
end getAllExps;

public function getAllExpsStmts "
  This function takes a list of statements and returns all expressions and subexpressions
  in all statements.
"
  input list<DAE.Statement> stmts;
  output list<DAE.Exp> exps;
algorithm
  (_, (_,exps)) := DAEUtil.traverseDAEEquationsStmts(stmts, Expression.traverseSubexpressionsHelper, (Expression.expressionCollector, {}));
end getAllExpsStmts;

public function getStatementSource
  input DAE.Statement stmt;
  output DAE.ElementSource source;
algorithm
  source := match stmt
    case DAE.STMT_ASSIGN(source=source) then source;
    case DAE.STMT_TUPLE_ASSIGN(source=source) then source;
    case DAE.STMT_ASSIGN_ARR(source=source) then source;
    case DAE.STMT_IF(source=source) then source;
    case DAE.STMT_FOR(source=source) then source;
    case DAE.STMT_PARFOR(source=source) then source;
    case DAE.STMT_WHILE(source=source) then source;
    case DAE.STMT_WHEN(source=source) then source;
    case DAE.STMT_ASSERT(source=source) then source;
    case DAE.STMT_TERMINATE(source=source) then source;
    case DAE.STMT_REINIT(source=source) then source;
    case DAE.STMT_NORETCALL(source=source) then source;
    case DAE.STMT_RETURN(source=source) then source;
    case DAE.STMT_BREAK(source=source) then source;
    case DAE.STMT_CONTINUE(source=source) then source;
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"Algorithm.getStatementSource"});
      then fail();
  end match;
end getStatementSource;

annotation(__OpenModelica_Interface="frontend_base");
end Algorithm;

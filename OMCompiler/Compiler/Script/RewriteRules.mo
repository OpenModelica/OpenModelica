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

encapsulated package RewriteRules
" file:        RewriteRules.mo
  package:     RewriteRules
  description: RewriteRules applies user given rewrite rules to the backend expressions


"

public import Absyn;
public import AbsynUtil;
public import DAE;
public import Global;

public uniontype Rule
 "rule to rewrite fromExp -> toExp"

 record BACKEND_RULE "rule to rewrite fromExp -> toExp, apply to the BackEnd AST exps"
   Absyn.Exp from;
   Absyn.Exp to;
 end BACKEND_RULE;

end Rule;

public type Rules = list<Rule>;

public uniontype Bind "a bind '$1' bound to an exp"

 record BACKEND_BIND "a bind '$1' bound to an exp (backend) "
   DAE.Exp slot;
   DAE.Exp value;
 end BACKEND_BIND;

end Bind;

public type Binds = list<Bind>;

protected import Dump;
protected import Error;
protected import Expression;
protected import ExpressionBasics;
protected import Flags;
protected import GlobalScript;
protected import GlobalScriptDump;
protected import Parser;
protected import System;

// backend rewrite stuff
// ----------------------
public function rewriteBackEnd
  input DAE.Exp inExp;
  output DAE.Exp outExp;
  output Boolean isChanged;
algorithm
  (outExp, isChanged) := match inExp
   local
     Rules rules;
     Boolean b;

   case _
     algorithm
       rules := getRulesBackEnd(getAllRules());
       (outExp, b) := matchAndRewriteExpBackEnd(inExp, rules);
     then
       (outExp, b);

  end match;
end rewriteBackEnd;

public function matchAndRewriteExpBackEnd
"tries to match each of the rewrite rule
 to the input expression and bind the place
 holders to actual expression"
  input DAE.Exp inExp;
  input Rules inRules;
  output DAE.Exp outExp;
  output Boolean changed;
algorithm
  (outExp, changed) := matchcontinue inRules
    local
      Absyn.Exp afrom, ato;
      DAE.Exp from, to;
      Rules rest;
      Binds binds;
      Boolean b;

    // nothing matched!
    case {} then (inExp, false);

    // matches the head
    case BACKEND_RULE(afrom, ato)::_
      algorithm
        from := Expression.fromAbsynExp(afrom);
        to :=  Expression.fromAbsynExp(ato);
        binds as _::_ := matchesBackEnd(inExp, from, {});
        outExp := rewriteExpBackEnd(to, binds);
        b := boolNot(referenceEq(inExp, outExp));
        print("BackEnd Exp:     " + ExpressionBasics.printExpStr(inExp) + "\n" +
              "BackEnd From:    " + ExpressionBasics.printExpStr(from) + "\n" +
              "BackEnd To:      " + ExpressionBasics.printExpStr(to) + "\n" +
              "BackEnd Rewrite: " + ExpressionBasics.printExpStr(outExp) + "\n---------\n");
      then
        (outExp, b);

    // not match for the head, try next
    case _::rest
      algorithm
        (outExp, b) := matchAndRewriteExpBackEnd(inExp, rest);
      then
        (outExp, b);
  end matchcontinue;
end matchAndRewriteExpBackEnd;

public function rewriteExpBackEnd
 input DAE.Exp inExp;
 input Binds inBinds;
 output DAE.Exp outExp;
algorithm
  (outExp, _) := Expression.traverseExpBottomUp(inExp, replaceBindsBackEnd, inBinds);
end rewriteExpBackEnd;

public function replaceBindsBackEnd
  input DAE.Exp inExp;
  input Binds inBinds;
  output DAE.Exp outExp;
  output Binds outBinds;
algorithm
  (outExp,outBinds) := match (inExp,inBinds)
    local
      DAE.Exp e1,e2;
      Binds bnds;

    case (e1 as DAE.CREF(_, _), bnds)
      algorithm
        e2 := replaceBindBackEnd(e1, bnds);
      then
        (e2, bnds);

    // leave as it is
    else (inExp,inBinds);

  end match;
end replaceBindsBackEnd;

public function replaceBindBackEnd
  input DAE.Exp inExp;
  input Binds inBinds;
  output DAE.Exp outExp;
protected
  DAE.Exp e, to;
algorithm
  for bind in inBinds loop
    BACKEND_BIND(e, to) := bind;

    if expEqual(inExp, e) then
      outExp := to;
      return;
    end if;
  end for;

  // Couldn't find matching binding, return inExp.
  outExp := inExp;
end replaceBindBackEnd;

public function matchesBackEnd
"@author: adrpo
 unifies two absyn expressions and if they match
 binds the placeholders '$1', '$2' to actual
 expressions from inExp.
 returns a list of BIND('$1', exp1)
 or fails if the expressions cannot be unified"
  input DAE.Exp inExp;
  input DAE.Exp inUnifyWith;
  input Binds inAcc;
  output Binds outBinds;
algorithm
  outBinds := matchcontinue(inExp, inUnifyWith)
    local
      DAE.Exp e1a, e2a, e1b, e2b, cond1a, cond1b;
      DAE.Operator op1a, op1b;
      Absyn.Path p1a, p1b;
      list<DAE.Exp> exps1a, exps1b;
      list<list<DAE.Exp>> expsLst1a, expsLst1b;
      Option<DAE.Exp> oe1a, oe1b;

    // we have a place holder
    case (_, DAE.CREF(_, _))
      algorithm
        true := isPlaceHolderBackEnd(inUnifyWith);
        outBinds := BACKEND_BIND(inUnifyWith, inExp)::inAcc;
      then
        outBinds;

    // must be equal
    case (DAE.ICONST(_), _)
      algorithm
        true := expEqual(inExp, inUnifyWith);
      then
        inAcc;

    case (DAE.RCONST(_), _)
      algorithm
        true := expEqual(inExp, inUnifyWith);
      then
        inAcc;

    case (DAE.SCONST(_), _)
      algorithm
        true := expEqual(inExp, inUnifyWith);
      then
        inAcc;

    case (DAE.BCONST(_), _)
      algorithm
        true := expEqual(inExp, inUnifyWith);
      then
        inAcc;

    // cref
    case (DAE.CREF(_, _), _)
      algorithm
        true := expEqual(inExp, inUnifyWith);
      then
        inAcc;

    case (DAE.BINARY(e1a, op1a, e2a), DAE.BINARY(e1b, op1b, e2b))
      algorithm
        true := operatorMatches(op1a, op1b);
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
        outBinds := matchesBackEnd(e2a, e2b, outBinds);
      then
        outBinds;

    case (DAE.UNARY(op1a, e1a), DAE.UNARY(op1b, e1b))
      algorithm
        true := operatorMatches(op1a, op1b);
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
      then
        outBinds;

    case (DAE.LBINARY(e1a, op1a, e2a), DAE.LBINARY(e1b, op1b, e2b))
      algorithm
        true := operatorMatches(op1a, op1b);
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
        outBinds := matchesBackEnd(e2a, e2b, outBinds);
      then
        outBinds;

    case (DAE.LUNARY(op1a, e1a), DAE.LUNARY(op1b, e1b))
      algorithm
        true := operatorMatches(op1a, op1b);
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
      then
        outBinds;

    case (DAE.RELATION(e1a, op1a, e2a, _, _), DAE.RELATION(e1b, op1b, e2b, _, _))
      algorithm
        true := operatorMatches(op1a, op1b);
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
        outBinds := matchesBackEnd(e2a, e2b, outBinds);
      then
        outBinds;

    case (DAE.IFEXP(cond1a, e1a, e2a), DAE.IFEXP(cond1b, e1b, e2b))
      algorithm
        outBinds := matchesBackEnd(cond1a, cond1b, inAcc);
        outBinds := matchesBackEnd(e1a, e1b, outBinds);
        outBinds := matchesBackEnd(e2a, e2b, outBinds);
      then
        outBinds;

    case (DAE.CALL(p1a, exps1a, _), DAE.CALL(p1b, exps1b, _))
      algorithm
        true := AbsynUtil.pathEqual(p1a, p1b);
        outBinds := matchesExpLstBackEnd(exps1a, exps1b, inAcc);
      then
        outBinds;

    case (DAE.PARTEVALFUNCTION(p1a, exps1a, _, _), DAE.PARTEVALFUNCTION(p1b, exps1b, _, _))
      algorithm
        true := AbsynUtil.pathEqual(p1a, p1b);
        outBinds := matchesExpLstBackEnd(exps1a, exps1b, inAcc);
      then
        outBinds;

    case (DAE.ARRAY(array = exps1a), DAE.ARRAY(array = exps1b))
      algorithm
        outBinds := matchesExpLstBackEnd(exps1a, exps1b, inAcc);
      then
        outBinds;

    case (DAE.MATRIX(matrix = expsLst1a), DAE.MATRIX(matrix = expsLst1b))
      algorithm
        outBinds := matchesExpLstLstBackEnd(expsLst1a, expsLst1b, inAcc);
      then
        outBinds;

    case (DAE.RANGE(_, e1a, oe1a, e2a), DAE.RANGE(_, e1b, oe1b, e2b))
      algorithm
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
        outBinds := matchesExpOptBackEnd(oe1a, oe1b, outBinds);
        outBinds := matchesBackEnd(e2a, e2b, outBinds);
      then
        outBinds;

    case (DAE.TUPLE(exps1a), DAE.TUPLE(exps1b))
      algorithm
        outBinds := matchesExpLstBackEnd(exps1a, exps1b, inAcc);
      then
        outBinds;

  end matchcontinue;
end matchesBackEnd;

public function matchesExpOptBackEnd
  input Option<DAE.Exp> inOExp1;
  input Option<DAE.Exp> inOExp2;
  input Binds inAcc;
  output Binds outBinds;
algorithm
  outBinds := match(inOExp1, inOExp2)
    local DAE.Exp e1a, e1b;
    case (NONE(), NONE()) then inAcc;
    case (SOME(e1a), SOME(e1b))
      algorithm
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
      then
        outBinds;
    else fail();
  end match;
end matchesExpOptBackEnd;

public function matchesExpLstBackEnd
  input list<DAE.Exp> inExps1;
  input list<DAE.Exp> inExps2;
  input Binds inAcc;
  output Binds outBinds;
algorithm
  outBinds := match(inExps1, inExps2)
    local
      DAE.Exp e1a, e1b;
      list<DAE.Exp> exps1a, exps1b;

    case ({}, {}) then inAcc;
    case (e1a::exps1a, e1b::exps1b)
      algorithm
        outBinds := matchesBackEnd(e1a, e1b, inAcc);
        outBinds := matchesExpLstBackEnd(exps1a, exps1b, outBinds);
      then
        outBinds;

  end match;
end matchesExpLstBackEnd;

public function matchesExpLstLstBackEnd
  input list<list<DAE.Exp>> inExps1;
  input list<list<DAE.Exp>> inExps2;
  input Binds inAcc;
  output Binds outBinds;
algorithm
  outBinds := match(inExps1, inExps2)
    local
      list<DAE.Exp> e1a, e1b;
      list<list<DAE.Exp>> exps1a, exps1b;

    case ({}, {}) then inAcc;
    case (e1a::exps1a, e1b::exps1b)
      algorithm
        outBinds := matchesExpLstBackEnd(e1a, e1b, inAcc);
        outBinds := matchesExpLstLstBackEnd(exps1a, exps1b, outBinds);
      then
        outBinds;

  end match;
end matchesExpLstLstBackEnd;

public function isPlaceHolderBackEnd
"@author: adrpo
 returns true if the expression is a cref of the form '$REST'"
 input DAE.Exp inExp;
 output Boolean isHolder;
algorithm
 isHolder := match inExp
   local
     Boolean b;
     Absyn.Ident name;

   case DAE.CREF(DAE.CREF_IDENT(ident = name), _)
     algorithm
       // find the string '$ at position 0
       b := intEq(System.stringFind(name, "'$"), 0);
     then
       b;
   else false;

 end match;
end isPlaceHolderBackEnd;

protected function expEqual
  input DAE.Exp e1;
  input DAE.Exp e2;
  output Boolean isEqual;
algorithm
  isEqual := match(e1, e2)
    local
      Integer i;
      Real r;

    // we need additional rules here for int/real
    case (DAE.ICONST(i), DAE.RCONST(r)) guard realEq(intReal(i), r)
      then
        true;

    case (DAE.RCONST(r), DAE.ICONST(i)) guard realEq(intReal(i), r)
      then
        true;

    // all others forward to expEqual
    else ExpressionBasics.expEqual(e1, e2);

  end match;
end expEqual;

protected function operatorMatches
"@author: adrpo
 note that this unifies operators
 op1 is DAE.Operator
 op2 is Absyn.Operator translated to DAE.Operator"
  input DAE.Operator op1;
  input DAE.Operator op2;
  output Boolean b;
algorithm
  b := match(op1, op2)
    local

    case (DAE.UMINUS_ARR(),DAE.UMINUS()) then true;
    case (DAE.ADD_ARR(),DAE.ADD()) then true;
    case (DAE.SUB_ARR(),DAE.SUB()) then true;
    case (DAE.MUL_ARR(),DAE.MUL()) then true;
    case (DAE.DIV_ARR(),DAE.DIV()) then true;
    case (DAE.MUL_ARRAY_SCALAR(),DAE.MUL()) then true;
    case (DAE.ADD_ARRAY_SCALAR(),DAE.ADD()) then true;
    case (DAE.SUB_SCALAR_ARRAY(),DAE.SUB()) then true;
    case (DAE.MUL_SCALAR_PRODUCT(),DAE.MUL()) then true;
    case (DAE.MUL_MATRIX_PRODUCT(),DAE.MUL()) then true;
    case (DAE.DIV_SCALAR_ARRAY(),DAE.DIV()) then true;
    case (DAE.DIV_ARRAY_SCALAR(),DAE.DIV()) then true;
    case (DAE.POW_SCALAR_ARRAY(),DAE.POW()) then true;
    case (DAE.POW_ARRAY_SCALAR(),DAE.POW()) then true;
    case (DAE.POW_ARR(),DAE.POW()) then true;
    case (DAE.POW_ARR2(),DAE.POW()) then true;

    // all other forward to Expression.operatorEqual
    else Expression.operatorEqual(op1, op2);

  end match;
end operatorMatches;

public function loadRules
algorithm
  () := match()
    local
      String file;

    case ()
      algorithm
        file := Flags.getConfigString(Flags.REWRITE_RULES_FILE);
        loadRulesFromFile(file);
      then ();

  end match;
end loadRules;

public function noRewriteRulesBackEnd
"@author: adrpo
 return true if we have no rewrite rules for backend"
  output Boolean noRules;
algorithm
  noRules := matchcontinue()

    case ()
      algorithm
        NONE() := getGlobalRoot(Global.rewriteRulesIndex);
      then
        true;

    case ()
      algorithm
        {} := getRulesBackEnd(getAllRules());
      then
        true;

    else false;

  end matchcontinue;
end noRewriteRulesBackEnd;

public function loadRulesFromFile
"load the rewite rules in the global array with index: Global.rewriteRulesIndex"
  input String inFile;
algorithm
  () := matchcontinue inFile
    local
      list<GlobalScript.Statement> stmts;
      Rules rules;
      Option<Rules> oR;

    // no file, set it to NONE
    case ""
      algorithm
        setGlobalRoot(Global.rewriteRulesIndex, NONE());
      then ();

    // already loaded
    case _
      algorithm
        oR := getGlobalRoot(Global.rewriteRulesIndex);
        true := isSome(oR);
      then ();

    // not loaded, load it
    case _
      algorithm
        NONE() := getGlobalRoot(Global.rewriteRulesIndex);
        GlobalScript.ISTMTS(stmts, _) := Parser.parseexp(inFile);
        rules := stmtsToRules(stmts, {});
        print("-------------\n");
        setGlobalRoot(Global.rewriteRulesIndex, SOME(rules));
      then
        ();

    else
      algorithm
        Error.addInternalError("Unable to parse rewrite rules file: " + inFile, sourceInfo());
        setGlobalRoot(Global.rewriteRulesIndex, NONE());
      then
        ();

  end matchcontinue;
end loadRulesFromFile;

public function clearRules
"clear the loaded rules"
algorithm
  setGlobalRoot(Global.rewriteRulesIndex, NONE());
end clearRules;

public function getAllRules
"get the loaded rules"
  output Rules outRules;
protected
  Option<Rules> orules;
algorithm
  orules := getGlobalRoot(Global.rewriteRulesIndex);
  SOME(outRules) := orules;
end getAllRules;

public function getRulesBackEnd
  input Rules inRules;
  output Rules outRules;
algorithm
  outRules := match inRules
    local
      Rules rest, lst;
      Rule r;

    case {} then {};

    case (r as BACKEND_RULE())::rest
      algorithm
        lst := getRulesBackEnd(rest);
      then r::lst;

    case _::rest then getRulesBackEnd(rest);

  end match;
end getRulesBackEnd;

protected function stmtsToRules
  input list<GlobalScript.Statement> inStmts;
  input Rules inAcc;
  output Rules outRules;
algorithm
  outRules := matchcontinue inStmts
    local
      list<GlobalScript.Statement> rest;
      GlobalScript.Statement s;
      Rules acc;
      Absyn.Exp from, to;

    // empty case
    case {} then listReverse(inAcc);

    // backend-rules
    case GlobalScript.IEXP(
           Absyn.CALL(
             Absyn.CREF_IDENT(name = "rewriteBackEnd"),
             Absyn.FUNCTIONARGS({from, to}, {}))
           )::rest
      algorithm
        print("BackEnd rule: " + Dump.printExpStr(from) + " -> " + Dump.printExpStr(to) + "\n");
        acc := stmtsToRules(rest, BACKEND_RULE(from, to)::inAcc);
      then
        acc;

    case s::_
      algorithm
        Error.addInternalError("Unable to parse rewrite rule: " + GlobalScriptDump.printIstmtStr(s), sourceInfo());
      then
        fail();

  end matchcontinue;
end stmtsToRules;

annotation(__OpenModelica_Interface="backend");
end RewriteRules;

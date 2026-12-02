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

encapsulated package CheckModel "
  file:        CheckModel.mo
  package:     CheckModel
  description: Check the Model.

"

public
  import DAE;

protected
  import ClassInf;
  import ComponentReference;
  import ComponentReferenceBasics;
  import DAEDump;
  import DAEUtil;
  import Debug;
  import Error;
  import Expression;
  import Flags;
  import List;
  import PrefixUtil;
  import UnorderedSet;

public function checkAndGetAlgorithmOutputs
"mahge:
counts the ouputs of algorithms depending on where the
section came from. If the algorithm section came from a scalar
component the it is counted acorrding to the inCrefExpansionRule.
However in some cases where algorithms come from a member of an array
of components expanding arrays and counting them as full in every
algorithm secion will cause duplicate countings.
See spec 3.3 Modelica spec 3.3 rev 11.1.2 and ticket 2452
"
  input DAE.Algorithm inAlgorithm;
  input DAE.ElementSource inSource;
  input DAE.Expand inCrefExpansionRule;
  output list<DAE.ComponentRef> outCrefLst;
algorithm
  outCrefLst := matchcontinue inSource
    local

    case DAE.SOURCE(instance = DAE.NOCOMPPRE())
      then algorithmOutputs(inAlgorithm, inCrefExpansionRule);

    // the algorithm came from a component that is member of an array or not
    case DAE.SOURCE()
      then
        if PrefixUtil.hasSubs(inSource.instance)
        then algorithmOutputs(inAlgorithm, DAE.NOT_EXPAND())
        else algorithmOutputs(inAlgorithm, inCrefExpansionRule);

    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"checkAndGetAlgorithmOutputs failed."});
      then fail();
  end matchcontinue;
end checkAndGetAlgorithmOutputs;

public function isCrefListAlgorithmOutput
"This function verfies if all crefs in crefList are outputs
 of the passed algorithm"
  input list<DAE.ComponentRef> crefList;
  input DAE.Algorithm inAlgorithm;
  input DAE.ElementSource inSource;
  input DAE.Expand inCrefExpansionRule;
  output Boolean outResult = false;
protected
  UnorderedSet<DAE.ComponentRef> ht;
  list<DAE.ComponentRef> algOutCrefs;
algorithm
  algOutCrefs := checkAndGetAlgorithmOutputs(inAlgorithm, inSource, inCrefExpansionRule);
  ht := UnorderedSet.fromList(algOutCrefs, ComponentReferenceBasics.hashComponentRef,
    ComponentReferenceBasics.crefEqual);

  for cr in crefList loop
    if not UnorderedSet.contains(cr, ht) then
      return;
    end if;
  end for;
  outResult := true;
end isCrefListAlgorithmOutput;

protected function algorithmOutputs "This function finds the the outputs of an algorithm.
  An input is all values that are reffered on the right hand side of any
  statement in the algorithm and an output is a variables belonging to the
  variables that are assigned a value in the algorithm. If a variable is an
  input and an output it will be treated as an output."
  input DAE.Algorithm inAlgorithm;
  input DAE.Expand inCrefExpansion "expand array to full dimension?";
  output list<DAE.ComponentRef> outCrefLst;
protected
  list<DAE.Statement> stmts;
algorithm
  DAE.ALGORITHM_STMTS(statementLst=stmts) := inAlgorithm;
  outCrefLst := algorithmStatementListOutputs(stmts, inCrefExpansion);
end algorithmOutputs;

public function algorithmStatementListOutputs "This function finds the the outputs of an algorithm.
  An input is all values that are reffered on the right hand side of any
  statement in the algorithm and an output is a variables belonging to the
  variables that are assigned a value in the algorithm. If a variable is an
  input and an output it will be treated as an output."
  input list<DAE.Statement> inStmts;
  input DAE.Expand inCrefExpansion "expand array to full dimension?";
  output list<DAE.ComponentRef> outCrefLst;
protected
  UnorderedSet<DAE.ComponentRef> outputs;
algorithm
  outputs := UnorderedSet.new(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);

  for stmt in inStmts loop
    statementOutputs(stmt, inCrefExpansion, outputs);
  end for;

  outCrefLst := UnorderedSet.toList(outputs);
end algorithmStatementListOutputs;

protected function statementListOutputs
  input list<DAE.Statement> statements;
  input DAE.Expand expand;
  input UnorderedSet<DAE.ComponentRef> outputs;
algorithm
  for stmt in statements loop
    statementOutputs(stmt, expand, outputs);
  end for;
end statementListOutputs;

protected function statementOutputs "Helper relation to algorithmOutputs"
  input DAE.Statement inStatement;
  input DAE.Expand expand "expand array to full dimension?";
  input UnorderedSet<DAE.ComponentRef> outputs;
algorithm
  () := matchcontinue inStatement
    local
      DAE.ComponentRef cr;
      DAE.Exp e, exp1;
      DAE.Statement stmt;
      list<DAE.Statement> stmts;
      DAE.Else elsebranch;
      list<DAE.Exp> expl;
      DAE.Type tp;
      DAE.Ident iteratorName;
      String str;
      list<DAE.Subscript> subs;

    // a := expr;
    case DAE.STMT_ASSIGN(exp1 = exp1)
      algorithm
        statementOutputsCrefFinder(exp1, expand, outputs);
      then ();

    // (a, b, ...) := expr;
    case DAE.STMT_TUPLE_ASSIGN(expExpLst = expl)
      algorithm
        for e in expl loop
          statementOutputsCrefFinder(e, expand, outputs);
        end for;
      then ();

    // a := expr;  // where a is array
    case DAE.STMT_ASSIGN_ARR(lhs=exp1)
      algorithm
        cr := Expression.expCref(exp1);
        subs := ComponentReference.crefLastSubs(cr);
        if not listEmpty(subs) // not an empty subs list
        then
          subs := List.fill(DAE.WHOLEDIM(), listLength(subs));
          cr := ComponentReference.crefSetLastSubs(cr, subs);
        end if;

        UnorderedSet.addList(ComponentReference.expandCref(cr, true), outputs);
      then ();

    case DAE.STMT_IF(statementLst = stmts, else_ = elsebranch)
      algorithm
        statementListOutputs(stmts, expand, outputs);
        statementElseOutputs(elsebranch, expand, outputs);
      then ();

    case DAE.STMT_FOR(type_=tp, iter = iteratorName, range = e, statementLst = stmts)
      algorithm
        // replace the iterator variable with the range expression
        cr := ComponentReferenceBasics.makeCrefIdent(iteratorName, tp, {});
        (stmts, _) := DAEUtil.traverseDAEEquationsStmts(stmts, Expression.traverseSubexpressionsHelper, (Expression.replaceCref, (cr, e)));
        statementListOutputs(stmts, DAE.EXPAND(), outputs);
      then ();

    case DAE.STMT_PARFOR(type_=tp, iter = iteratorName, range = e, statementLst = stmts)
      algorithm
        // replace the iterator variable with the range expression
        cr := ComponentReferenceBasics.makeCrefIdent(iteratorName, tp, {});
        (stmts, _) := DAEUtil.traverseDAEEquationsStmts(stmts, Expression.traverseSubexpressionsHelper, (Expression.replaceCref, (cr, e)));
        statementListOutputs(stmts, DAE.EXPAND(), outputs);
      then ();

    case DAE.STMT_WHILE(statementLst = stmts)
      algorithm
        statementListOutputs(stmts, expand, outputs);
      then ();

    case DAE.STMT_WHEN(statementLst = stmts, elseWhen = NONE())
      algorithm
        statementListOutputs(stmts, expand, outputs);
      then ();

    case DAE.STMT_WHEN(statementLst = stmts, elseWhen = SOME(stmt))
      algorithm
        statementListOutputs(stmts, expand, outputs);
        statementOutputs(stmt, expand, outputs);
      then ();

    case DAE.STMT_ASSERT() then ();
    case DAE.STMT_TERMINATE() then ();

    // reinit is not a output
    case DAE.STMT_REINIT() then ();
    case DAE.STMT_NORETCALL() then ();
    case DAE.STMT_RETURN(_) then ();
    case DAE.STMT_BREAK(_) then ();
    case DAE.STMT_CONTINUE(_) then ();
    case DAE.STMT_ARRAY_INIT() then ();
    // MetaModelica extension. KS
    case DAE.STMT_FAILURE(body = stmts)
      algorithm
        statementListOutputs(stmts, expand, outputs);
      then ();

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        str := DAEDump.ppStatementStr(inStatement);
        Debug.traceln("- CheckModel.statementOutputs failed for " + str);
      then
        fail();

  end matchcontinue;
end statementOutputs;

protected function statementElseOutputs "Helper function to statementOutputs"
  input DAE.Else inElseBranch;
  input DAE.Expand expand "expand array to full dimension?";
  input UnorderedSet<DAE.ComponentRef> outputs;
algorithm
  () := match inElseBranch
    case DAE.NOELSE() then ();

    case DAE.ELSEIF()
      algorithm
        statementListOutputs(inElseBranch.statementLst, expand, outputs);
        statementElseOutputs(inElseBranch.else_, expand, outputs);
      then
        ();

    case DAE.ELSE()
      algorithm
        statementListOutputs(inElseBranch.statementLst, expand, outputs);
      then
        ();
  end match;
end statementElseOutputs;

protected function statementOutputsCrefFinder
  input DAE.Exp exp;
  input DAE.Expand expand;
  input UnorderedSet<DAE.ComponentRef> outputs;
algorithm
  _ := Expression.traverseExpTopDown(exp,
    function statementOutputsCrefFinder_traverser(expand = expand, outputs = outputs), 0);
end statementOutputsCrefFinder;

protected function statementOutputsCrefFinder_traverser "author: Frenkel TUD 2012-06"
  input output DAE.Exp inExp;
  input        DAE.Expand expand;
  input        UnorderedSet<DAE.ComponentRef> outputs;
        output Boolean cont;
  input output Integer dummy;
algorithm
  cont := matchcontinue (inExp, expand)
    local
      DAE.Exp exp, e1, e2;
      DAE.ComponentRef cr, first_cref;

    // Skip wild
    case (DAE.CREF(componentRef=DAE.WILD()), _)
      then false;

    // Skip time
    case (DAE.CREF(componentRef=DAE.CREF_IDENT(ident="time", subscriptLst={})), _)
      then false;

    // Skip external Objects
    case (DAE.CREF(ty=DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ())), _)
      then false;

    // records are not arays, expand them always
    case (DAE.CREF(componentRef=cr, ty=DAE.T_COMPLEX(complexClassType = ClassInf.RECORD())), _)
      algorithm
        cr := ComponentReference.crefStripSubs(cr);
        UnorderedSet.addList(ComponentReference.expandCref(cr, true), outputs);
      then
        false;

    // NOT_EXPAND strategy (needed for equations translated to algorithms)
    case (DAE.CREF(componentRef=cr), DAE.NOT_EXPAND())
      algorithm
        UnorderedSet.add(cr, outputs);
      then
        false;

    // EXPAND
    /* mahge:
      Modelica spec 3.3 rev 11.1.2
      "If at least one element of an array appears on the left hand side of the assignment operator, then the
       complete array is initialized in this algorithm section"
      So we strip the all subs except for model subs and send the whole array to expansion. i.e. we consider the whole array as modified.
    */
    case (DAE.CREF(componentRef=cr), _)
      algorithm
        cr := ComponentReference.crefStripSubsExceptModelSubs(cr);
        // check if first element already is in the set and only expand if not (saves a lot of expand work)
        // ticket #7832
        first_cref := ComponentReference.crefArrayGetFirstCref(cr);
        if not UnorderedSet.contains(first_cref, outputs) then
          UnorderedSet.addList(ComponentReference.expandCref(cr, true), outputs);
        end if;
      then
        false;

    case (DAE.ASUB(exp=exp), _)
      algorithm
        statementOutputsCrefFinder(exp, expand, outputs);
      then
        false;

    case (DAE.TSUB(exp=exp), _)
      algorithm
        statementOutputsCrefFinder(exp, expand, outputs);
      then
        false;

    case (DAE.RELATION(), _)
      then false;

    case (DAE.RANGE(), _)
      then false;

    case (DAE.IFEXP(expThen=e1, expElse=e2), _)
      algorithm
        statementOutputsCrefFinder(e1, expand, outputs);
        statementOutputsCrefFinder(e2, expand, outputs);
      then
        false;

    else true;
  end matchcontinue;
end statementOutputsCrefFinder_traverser;

annotation(__OpenModelica_Interface="frontend");
end CheckModel;

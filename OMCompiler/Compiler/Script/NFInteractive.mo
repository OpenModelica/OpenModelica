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

encapsulated package NFInteractive
" file:        NFInteractive.mo
  package:     NFInteractive
  description: Evaluates script statements with the new frontend.

  Script variables are kept in NFScriptVariables, where the new frontend reads
  them, see NFInst.instScriptCref."

public
import Absyn;
import GlobalScript;

protected
import AbsynUtil;
import BackendInterface;
import Ceval;
import CevalFunction;
import DAE;
import Error;
import ErrorTypes;
import Expression;
import Global;
import MutableWeak;
import NFCall;
import NFCeval;
import NFExpression;
import NFFunction.Function;
import NFInst;
import NFInstanceAPI;
import NFInstContext;
import NFInstNode.InstNode;
import NFScriptVariables;
import NFScriptVariables.ScriptValue;
import NFSubscript;
import NFType;
import NFTyping;
import SymbolTable;
import System;
import Types;
import TypesDump;
import Util;
import Values;
import ValuesDump;
import ValuesUtil;

constant NFInstContext.Type CONTEXT = NFInstContext.SCRIPTING;

uniontype EvalResult
  record EXP
    NFExpression exp "The evaluated expression.";
  end EXP;

  record API_VALUE
    "The value a scripting API function returned, which its declared output
     type does not always describe."
    Values.Value value;
    DAE.Type ty "The type of the call, for an empty array.";
  end API_VALUE;
end EvalResult;

public
function evaluate
  "Evaluates a statement and returns what it prints. An expression that fails
   prints nothing; a failing statement fails, as in the old frontend's loop."
  input GlobalScript.Statement statement;
  output String result;
protected
  Option<Boolean> api_mode;
algorithm
  api_mode := NFInstContext.setApiMode(false);
  try
    result := evaluateStatement(statement);
  else
    releaseClearedScope();
    NFInstContext.restoreApiMode(api_mode);
    fail();
  end try;
  releaseClearedScope();
  NFInstContext.restoreApiMode(api_mode);
end evaluate;

function evaluateStatement
  input GlobalScript.Statement statement;
  output String result;
protected
  Absyn.Algorithm alg;
  SourceInfo info;
algorithm
  result := match statement
    case GlobalScript.IEXP()
      algorithm
        try
          result := ValuesDump.valStringInteractive(resultValue(evaluateExp(statement.exp, statement.info)));
        else
          result := "";
        end try;
      then
        result;

    case GlobalScript.IALG(algItem = Absyn.ALGORITHMITEM(algorithm_ = alg, info = info))
      then evaluateAlgorithm(alg, info, printResult = true);

    else "";
  end match;
end evaluateStatement;

function releaseClearedScope
  "clear() and clearProgram() drop the top scope but leave its nodes to the
   end of the statement, which may still be evaluating in it."
algorithm
  if listEmpty(getGlobalRoot(Global.instNFNodeCacheIndex)) then
    MutableWeak.clearRoots();
  end if;
end releaseClearedScope;

function valueExp
  "A value of a script variable as an expression, for a value that
   NFScriptVariables does not keep as a literal. The type is that of the
   variable, which gives the element type of an empty array."
  input Values.Value value;
  input DAE.Type ty;
  output Absyn.Exp exp;
algorithm
  try
    exp := emptyArrayExp(value, ty);
  else
    exp := valueAbsynExp(value);
    // Absyn holds strings as written, with escape sequences.
    (exp, _) := AbsynUtil.traverseExp(exp, escapeString, 0);
  end try;
end valueExp;

function variableType
  "The type of a script variable, as typeOf prints it."
  input String name;
  output DAE.Type ty;
protected
  ScriptValue value;
algorithm
  value := NFScriptVariables.get(name);

  ty := match value
    case ScriptValue.LITERAL()
      guard NFType.hasZeroDimension(NFExpression.typeOf(value.exp))
      then NFType.toDAE(NFExpression.typeOf(value.exp));

    case ScriptValue.VALUE()
      guard isEmptyArray(value.value) and not Types.isUnknownType(value.ty)
      then value.ty;

    else Types.typeOfValue(NFScriptVariables.toValue(value));
  end match;
end variableType;

protected
function valueAbsynExp
  "Expression.unelabExp(ValuesUtil.valueExp(value)), extended to code values
   (type and variable names) and arrays of them."
  input Values.Value value;
  output Absyn.Exp exp;
algorithm
  exp := match value
    case Values.CODE() then Absyn.CODE(value.A);
    case Values.ARRAY() guard isCodeValue(value)
      then Absyn.ARRAY(list(valueAbsynExp(v) for v in value.valueLst));
    else Expression.unelabExp(ValuesUtil.valueExp(value));
  end match;
end valueAbsynExp;

function isCodeValue
  "True for a code value and for an array whose first element is one."
  input Values.Value value;
  output Boolean res;
algorithm
  res := match value
    local
      Values.Value v;
    case Values.CODE() then true;
    case Values.ARRAY(valueLst = v :: _) then isCodeValue(v);
    else false;
  end match;
end isCodeValue;

function escapeString
  input output Absyn.Exp exp;
  input output Integer dummy;
algorithm
  exp := match exp
    case Absyn.STRING() then Absyn.STRING(System.escapedString(exp.value, false));
    else exp;
  end match;
end escapeString;

function isEmptyArray
  input Values.Value value;
  output Boolean res;
algorithm
  res := match value
    case Values.ARRAY() then listMember(0, value.dimLst);
    else false;
  end match;
end isEmptyArray;

function emptyArrayExp
  "An empty array value has no elements to tell its element type, so it is
   fill(e, dims) with e the zero of the element type the variable was given."
  input Values.Value value;
  input DAE.Type ty;
  output Absyn.Exp exp;
protected
  list<Integer> dims;
  Absyn.Exp elt;
algorithm
  Values.ARRAY(dimLst = dims) := value;
  true := listMember(0, dims);
  elt := match Types.arrayElementType(ty)
    case DAE.T_STRING() then Absyn.STRING("");
    case DAE.T_INTEGER() then Absyn.INTEGER(0);
    case DAE.T_REAL() then Absyn.REAL("0.0");
    case DAE.T_BOOL() then Absyn.BOOL(false);
  end match;
  exp := Absyn.CALL(Absyn.CREF_IDENT("fill", {}),
    Absyn.FUNCTIONARGS(elt :: list(Absyn.INTEGER(d) for d in dims), {}), {});
end emptyArrayExp;

function evaluateExp
  input Absyn.Exp absynExp;
  input SourceInfo info;
  input Boolean firstOutput = false "Only the first output of a call with several outputs.";
  output EvalResult result;
protected
  InstNode top;
  NFExpression exp;
  NFType ty;
  NFCeval.EvalTarget target = NFCeval.EvalTarget.new(info, CONTEXT);
  Values.Value value;
algorithm
  (_, top) := NFInstanceAPI.mkTop(SymbolTable.getAbsyn(), SOME(SymbolTable.getSCode()), "<interactive>");
  exp := NFInst.instExp(absynExp, top, CONTEXT, info);
  (exp, ty) := NFTyping.typeExp(exp, CONTEXT, info);

  result := match exp
    local
      Function fn;
      list<NFExpression> args;
      Values.Value v;
      NFExpression e;

    case NFExpression.CALL(call = NFCall.TYPED_CALL(fn = fn, arguments = args))
      guard Function.isBuiltin(fn) and Function.isScripting(fn)
      algorithm
        value := BackendInterface.evalScriptingFunction(
          AbsynUtil.pathFirstIdent(Function.nameConsiderBuiltin(fn)),
          list(NFExpression.toDAEValue(NFCeval.evalExp(arg, target)) for arg in args), info);

        if firstOutput and NFType.isTuple(ty) then
          value := match value
            case Values.TUPLE(valueLst = v :: _) then v;
            else value;
          end match;
          ty := NFType.firstTupleType(ty);
        end if;
      then
        API_VALUE(value, if isEmptyArray(value) then NFType.toDAE(ty) else DAE.T_UNKNOWN_DEFAULT);

    else
      algorithm
        exp := NFCeval.evalExp(exp, target);

        if firstOutput and NFType.isTuple(ty) then
          exp := match exp
            case NFExpression.TUPLE(elements = e :: _) then e;
            else exp;
          end match;
        end if;
      then
        EXP(exp);
  end match;
end evaluateExp;

function resultValue
  input EvalResult result;
  output Values.Value value;
algorithm
  value := match result
    case EXP() then NFExpression.toDAEValue(result.exp);
    case API_VALUE() then result.value;
  end match;
end resultValue;

function resultScriptValue
  input EvalResult result;
  output ScriptValue value;
algorithm
  value := match result
    case EXP() then NFScriptVariables.fromExp(result.exp);
    case API_VALUE() then NFScriptVariables.fromValue(result.value, result.ty);
  end match;
end resultScriptValue;

function resultExp
  "The result as an expression. Fails for an API value that is not a literal."
  input EvalResult result;
  output NFExpression exp;
protected
  NFExpression e;
algorithm
  exp := match result
    case EXP() then result.exp;
    case API_VALUE()
      algorithm
        ScriptValue.LITERAL(exp = e) := NFScriptVariables.fromValue(result.value, result.ty);
      then
        e;
  end match;
end resultExp;

function evaluateAlgorithm
  input Absyn.Algorithm alg;
  input SourceInfo info;
  input Boolean printResult = false;
  output String result = "";
protected
  EvalResult res;
  list<EvalResult> results;
  list<Absyn.Exp> lhs;
  Absyn.ComponentRef cref;
algorithm
  () := match alg
    case Absyn.ALG_ASSIGN(assignComponent = Absyn.CREF(cref as Absyn.CREF_IDENT()))
      algorithm
        res := evaluateExp(alg.value, info, firstOutput = true);
        assignVariable(cref, res, info);

        if printResult then
          result := ValuesDump.valStringInteractive(resultValue(res));
        end if;
      then
        ();

    case Absyn.ALG_ASSIGN(assignComponent = Absyn.TUPLE(expressions = lhs))
      algorithm
        results := tupleResults(evaluateExp(alg.value, info));

        for e in lhs loop
          res :: results := results;

          () := match e
            case Absyn.CREF(Absyn.CREF_IDENT())
              algorithm
                assignVariable(e.componentRef, res, info);
              then
                ();

            case Absyn.CREF(Absyn.WILD()) then ();
          end match;
        end for;
      then
        ();

    case Absyn.ALG_NORETCALL()
      algorithm
        _ := evaluateExp(Absyn.CALL(alg.functionCall, alg.functionArgs, {}), info);
      then
        ();

    case Absyn.ALG_IF()
      algorithm
        evaluateIf((alg.ifExp, alg.trueBranch) :: alg.elseIfAlgorithmBranch, alg.elseBranch, info);
      then
        ();

    case Absyn.ALG_WHILE()
      algorithm
        while evaluateCondition(alg.boolExpr, info, Error.WHILE_CONDITION_TYPE_ERROR) loop
          evaluateAlgorithmItems(alg.whileBody);
        end while;
      then
        ();

    case Absyn.ALG_FOR(iterators = {Absyn.ITERATOR(guardExp = NONE(), range = SOME(_))})
      algorithm
        evaluateFor(listHead(alg.iterators), alg.forBody, info);
      then
        ();
  end match;
end evaluateAlgorithm;

function tupleResults
  input EvalResult result;
  output list<EvalResult> results;
algorithm
  results := match result
    local
      list<NFExpression> expl;
      list<Values.Value> values;

    case EXP(exp = NFExpression.TUPLE(elements = expl)) then list(EXP(e) for e in expl);
    case API_VALUE(value = Values.TUPLE(valueLst = values))
      then list(API_VALUE(v, DAE.T_UNKNOWN_DEFAULT) for v in values);
  end match;
end tupleResults;

function evaluateIf
  input list<tuple<Absyn.Exp, list<Absyn.AlgorithmItem>>> branches;
  input list<Absyn.AlgorithmItem> elseBranch;
  input SourceInfo info;
algorithm
  for branch in branches loop
    if evaluateCondition(Util.tuple21(branch), info, Error.IF_CONDITION_TYPE_ERROR) then
      evaluateAlgorithmItems(Util.tuple22(branch));
      return;
    end if;
  end for;

  evaluateAlgorithmItems(elseBranch);
end evaluateIf;

function evaluateAlgorithmItems
  input list<Absyn.AlgorithmItem> items;
algorithm
  for item in items loop
    () := match item
      case Absyn.ALGORITHMITEM()
        algorithm
          evaluateAlgorithm(item.algorithm_, item.info);
        then
          ();

      else ();
    end match;
  end for;
end evaluateAlgorithmItems;

function evaluateCondition
  input Absyn.Exp condition;
  input SourceInfo info;
  input ErrorTypes.Message errorMessage;
  output Boolean res;
protected
  EvalResult result;
  Values.Value value;
  Boolean b;
algorithm
  result := evaluateExp(condition, info);

  res := match result
    case EXP(exp = NFExpression.BOOLEAN(value = b)) then b;
    case API_VALUE(value = Values.BOOL(boolean = b)) then b;
    else
      algorithm
        value := resultValue(result);
        Error.addSourceMessage(errorMessage, {ValuesDump.valString(value),
          TypesDump.unparseTypeNoAttr(Types.typeOfValue(value))}, info);
      then
        fail();
  end match;
end evaluateCondition;

function evaluateFor
  "Evaluates a for loop; a range is stepped through without building it. The
   iterator hides a variable with the same name until the loop ends."
  input Absyn.ForIterator iterator;
  input list<Absyn.AlgorithmItem> body;
  input SourceInfo info;
protected
  String name;
  Absyn.Exp range;
  Option<ScriptValue> hidden;
algorithm
  Absyn.ITERATOR(name = name, range = SOME(range)) := iterator;

  try
    hidden := SOME(NFScriptVariables.get(name));
  else
    hidden := NONE();
  end try;

  try
    evaluateRange(name, range, body, info);
  else
    restoreVariable(name, hidden);
    fail();
  end try;

  restoreVariable(name, hidden);
end evaluateFor;

function evaluateRange
  input String name;
  input Absyn.Exp range;
  input list<Absyn.AlgorithmItem> body;
  input SourceInfo info;
protected
  Values.Value value, step, stop;
  EvalResult result;
algorithm
  () := match range
    case Absyn.RANGE()
      algorithm
        value := resultValue(evaluateExp(range.start, info));
        step := match range.step
          local
            Absyn.Exp e;
          case SOME(e) then resultValue(evaluateExp(e, info));
          else Values.INTEGER(1);
        end match;
        stop := resultValue(evaluateExp(range.stop, info));

        while ValuesUtil.safeLessEq(value, stop) loop
          evaluateIteration(name, NFScriptVariables.fromValue(value, DAE.T_UNKNOWN_DEFAULT), body);
          value := ValuesUtil.safeIntRealOp(value, step, Values.ADDOP());
        end while;
      then
        ();

    else
      algorithm
        result := evaluateExp(range, info);

        () := match result
          local
            array<NFExpression> elements;
            list<Values.Value> values;

          case EXP(exp = NFExpression.ARRAY(elements = elements))
            algorithm
              for e in elements loop
                evaluateIteration(name, NFScriptVariables.fromExp(e), body);
              end for;
            then
              ();

          case API_VALUE(value = Values.ARRAY(valueLst = values))
            algorithm
              for v in values loop
                evaluateIteration(name, NFScriptVariables.fromValue(v, DAE.T_UNKNOWN_DEFAULT), body);
              end for;
            then
              ();

          else
            algorithm
              Error.addSourceMessage(Error.NOT_ARRAY_TYPE_IN_FOR_STATEMENT,
                {ValuesDump.valString(resultValue(result))}, info);
            then
              fail();
        end match;
      then
        ();
  end match;
end evaluateRange;

function evaluateIteration
  input String name;
  input ScriptValue value;
  input list<Absyn.AlgorithmItem> body;
algorithm
  NFScriptVariables.set(name, value);
  evaluateAlgorithmItems(body);
end evaluateIteration;

function restoreVariable
  input String name;
  input Option<ScriptValue> value;
algorithm
  if isSome(value) then
    NFScriptVariables.set(name, Util.getOption(value));
  else
    NFScriptVariables.remove(name);
  end if;
end restoreVariable;

function assignVariable
  input Absyn.ComponentRef cref;
  input EvalResult result;
  input SourceInfo info;
protected
  String name;
  list<Absyn.Subscript> absyn_subs;
  list<NFSubscript> subs;
  Values.Value value;
  DAE.Type ty;
algorithm
  Absyn.CREF_IDENT(name = name, subscripts = absyn_subs) := cref;

  if listEmpty(absyn_subs) then
    NFScriptVariables.set(name, resultScriptValue(result));
    return;
  end if;

  subs := list(evaluateSubscript(s, info) for s in absyn_subs);

  if not NFScriptVariables.contains(name) then
    Error.addMessage(Error.SLICE_ASSIGN_NON_ARRAY, {name});
    fail();
  end if;

  () := match NFScriptVariables.get(name)
    case ScriptValue.LITERAL(exp = NFExpression.ARRAY())
      algorithm
        NFScriptVariables.assignElement(name, subs, resultExp(result), info);
      then
        ();

    // An array of records, for example.
    case ScriptValue.VALUE(value = value as Values.ARRAY(), ty = ty)
      algorithm
        value := CevalFunction.assignVector(resultValue(result), value,
          list(daeSubscript(s) for s in subs), Ceval.noVariables());
        NFScriptVariables.set(name, ScriptValue.VALUE(value, ty));
      then
        ();
  end match;
end assignVariable;

function evaluateSubscript
  input Absyn.Subscript sub;
  input SourceInfo info;
  output NFSubscript outSub;
protected
  NFExpression exp;
algorithm
  outSub := match sub
    case Absyn.NOSUB() then NFSubscript.WHOLE();
    case Absyn.SUBSCRIPT()
      algorithm
        exp := resultExp(evaluateExp(sub.subscript, info));
      then
        match exp
          case NFExpression.INTEGER() then NFSubscript.INDEX(exp);
          case NFExpression.ARRAY() then NFSubscript.SLICE(exp);
        end match;
  end match;
end evaluateSubscript;

function daeSubscript
  input NFSubscript sub;
  output DAE.Subscript dsub;
algorithm
  dsub := match sub
    case NFSubscript.INDEX() then DAE.INDEX(DAE.ICONST(NFExpression.toInteger(sub.index)));
    case NFSubscript.SLICE() then DAE.SLICE(ValuesUtil.valueExp(NFExpression.toDAEValue(sub.slice)));
    else DAE.WHOLEDIM();
  end match;
end daeSubscript;

annotation(__OpenModelica_Interface="backend_main");
end NFInteractive;

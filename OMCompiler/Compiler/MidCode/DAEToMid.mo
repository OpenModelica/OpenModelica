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

encapsulated package DAEToMid

public
import MidCode;
import SimCodeFunction;

function DAEFunctionsToMid
  input list<SimCodeFunction.Function> simfuncs;
  output list<MidCode.Function> midfuncs;
algorithm
  midfuncs := list(DAEFunctionToMid(simfunc) for simfunc in simfuncs);
end DAEFunctionsToMid;

protected
import Absyn;
import DAE;
import DAEDump;
import MidToMid;
import SimCode;
import Expression;
import ExpressionDump;
import ComponentReference;
protected import ComponentReferenceBasics;
import System;
import DoubleEnded;
import Mutable;
import BaseHashTable;
import HashTableMidVar;
import Error;
import Types;

uniontype State
  record STATE
    DoubleEnded.MutableList<MidCode.Var> locals;
    DoubleEnded.MutableList<MidCode.VarBuf> localBufs;
    DoubleEnded.MutableList<MidCode.VarBufPtr> localBufPtrs;
    DoubleEnded.MutableList<MidCode.Block> blocks;
    DoubleEnded.MutableList<MidCode.Stmt> stmts;
    Mutable.Mutable<Integer> blockid;
    Mutable.Mutable<list<Integer>> continuejumps;
    Mutable.Mutable<list<Integer>> breakjumps;
    Mutable.Mutable<HashTableMidVar.HashTable> vars;
  end STATE;
end State;

function listZip<X,Y>
  "List.zip fails for lists of unequal length
   but truncating is the more common semantics."
  input  list<X>          xs;
  input  list<Y>          ys;
  output list<tuple<X,Y>> zs;
protected
  list<X> xs_;
  list<Y> ys_;
  X x;
  Y y;
algorithm
  zs := match (xs,ys)
    case ({}   ,  _)    then {};
    case (_    , {})    then {};
    case (x::xs_, y::ys_) then (x,y) :: listZip(xs_,ys_);
  end match;
end listZip;

function GenTmpVar
  input DAE.Type ty;
  input State state;
  output MidCode.Var var;
algorithm
  var := MidCode.VAR("_tmp_" + intString(System.tmpTickIndex(46)), ty, false);
  DoubleEnded.push_back(state.locals, var);
end GenTmpVar;

function GenBlockId
  output Integer id;
algorithm
  id := System.tmpTickIndex(45);
end GenBlockId;

function ConvertSimCodeVars
  input SimCodeFunction.Variable simcodevar;
  input State state;
  output MidCode.Var var;
algorithm
  var := match simcodevar
    local
    MidCode.Var midcodevar;
    case SimCodeFunction.VARIABLE(__)
    algorithm
      midcodevar := CrefToMidVar(simcodevar.name, state);
      () := match simcodevar.value
        local
          DAE.Exp exp;
        case NONE() then ();
        case SOME(exp)
        algorithm
          stateAddStmt(MidCode.ASSIGN(midcodevar, ExpToMid(exp, state)), state);
        then ();
      end match;
    then midcodevar;
  end match;
end ConvertSimCodeVars;

function GetCrefIndexVar
  input DAE.ComponentRef cref;
  input State state;
  output Option<MidCode.Var> var;
protected
  list<DAE.Subscript> subscripts;
algorithm
  subscripts := ComponentReference.crefLastSubs(cref);

  var := match subscripts
    local
      DAE.Subscript subscript;
      MidCode.Var indexvar;
    case {} then NONE();
    case {subscript as DAE.INDEX(__)}
    algorithm
      indexvar := RValueToVar(ExpToMid(subscript.exp, state), state);
    then SOME(indexvar);
  end match;
end GetCrefIndexVar;

function CrefToMidVar
  //TODO: handle scopes better
  input DAE.ComponentRef cref;
  input State state;
  output MidCode.Var var;
protected
  String ident;
  DAE.Type ty;
algorithm
  if not BaseHashTable.hasKey(cref, Mutable.access(state.vars)) then
    (ident, ty) := match cref
    local
      String ident_;
      DAE.Type ty_;
    case DAE.CREF_IDENT(ident_, ty_, _) then (ident_, ty_);
    else
    algorithm
      Error.addInternalError("CrefToMidVar error", sourceInfo());
    then fail();
    end match;
    Mutable.update(state.vars, BaseHashTable.add((cref, MidCode.VAR(ident, Types.complicateType(ty), false)), Mutable.access(state.vars)));
  end if;
  var := BaseHashTable.get(cref, Mutable.access(state.vars));
end CrefToMidVar;

function RValueType
  input MidCode.RValue rvalue;
  output DAE.Type ty;
algorithm
  ty := match rvalue
    case MidCode.VARIABLE(__) then rvalue.src.ty;
    //TODO: move comparisons to separate?
    case MidCode.BINARYOP(__) then match rvalue.op
      case MidCode.LESS() then DAE.T_BOOL_DEFAULT;
      case MidCode.LESSEQ() then DAE.T_BOOL_DEFAULT;
      case MidCode.GREATER() then DAE.T_BOOL_DEFAULT;
      case MidCode.GREATEREQ() then DAE.T_BOOL_DEFAULT;
      case MidCode.EQUAL() then DAE.T_BOOL_DEFAULT;
      case MidCode.NEQUAL() then DAE.T_BOOL_DEFAULT;
      else then rvalue.lsrc.ty;
      end match;
    case MidCode.UNARYOP(MidCode.BOX(),_) then Types.boxIfUnboxedType(rvalue.src.ty);
    case MidCode.UNARYOP(MidCode.UNBOX(),_) then Types.unboxedType(rvalue.src.ty);
    //TODO: separate CAST? since has new type
    case MidCode.UNARYOP(__) then rvalue.src.ty;
    case MidCode.LITERALINTEGER(__) then DAE.T_INTEGER_DEFAULT;
    case MidCode.LITERALREAL(__) then DAE.T_REAL_DEFAULT;
    case MidCode.LITERALBOOLEAN(__) then DAE.T_BOOL_DEFAULT;
    case MidCode.LITERALSTRING(__) then DAE.T_STRING_DEFAULT;
    case MidCode.LITERALMETATYPE(__) then rvalue.ty;
    case MidCode.METAFIELD(__) then rvalue.ty;
    case MidCode.UNIONTYPEVARIANT(__) then DAE.T_INTEGER_DEFAULT;
    case MidCode.ISCONS(__) then DAE.T_BOOL_DEFAULT;
    case MidCode.ISSOME(__) then DAE.T_BOOL_DEFAULT;
    else
    algorithm
      Error.addInternalError("Could not find the correct type of an RValue.\n", sourceInfo());
    then fail();
  end match;
end RValueType;

function RValueToVar
  input MidCode.RValue rvalue;
  input State state;
  output MidCode.Var var;
algorithm
var := match rvalue
  local
    MidCode.Var tmpvar;
  case MidCode.VARIABLE(__) then rvalue.src;
  else
  algorithm
    tmpvar := GenTmpVar(Types.complicateType(RValueType(rvalue)),state);
    DoubleEnded.push_back(state.stmts, MidCode.ASSIGN(tmpvar, rvalue));
  then tmpvar;
end match;
end RValueToVar;

function DAEFunctionToMid
  input SimCodeFunction.Function simfunc;
  output MidCode.Function midfunc;
protected
  State state;
  DoubleEnded.MutableList<MidCode.Var> inputs;
  DoubleEnded.MutableList<MidCode.Var> outputs;
  Absyn.Path path;
  Integer labelFirst;

algorithm
  System.tmpTickReset(47); //jump buffers
  System.tmpTickReset(46); //variables
  System.tmpTickReset(45); //block ids

  () := match simfunc
  local
    Absyn.Path name;
    list<SimCodeFunction.Variable> outVars;
    list<SimCodeFunction.Variable> functionArguments;
    list<SimCodeFunction.Variable> variableDeclarations;
    list<DAE.Statement> body;

  case SimCodeFunction.FUNCTION(name, outVars, functionArguments, variableDeclarations, body, _, _)
  algorithm
    labelFirst := GenBlockId();
    path := name;
    inputs := DoubleEnded.fromList({});
    outputs := DoubleEnded.fromList({});
    state := STATE(DoubleEnded.fromList({}),
                   DoubleEnded.fromList({}),
                   DoubleEnded.fromList({}),
                   DoubleEnded.fromList({}),
                   DoubleEnded.fromList({}),
                   Mutable.create(labelFirst),
                   Mutable.create({}),
                   Mutable.create({}),
                   Mutable.create(HashTableMidVar.emptyHashTable()));
    for simcodeVar in variableDeclarations loop
      DoubleEnded.push_back(state.locals, ConvertSimCodeVars(simcodeVar, state));
    end for;
    for simcodeVar in outVars loop
      DoubleEnded.push_back(outputs, ConvertSimCodeVars(simcodeVar, state));
    end for;
    for simcodeVar in functionArguments loop
      DoubleEnded.push_back(inputs, ConvertSimCodeVars(simcodeVar, state));
    end for;

    StmtsToMid(body, state);
  then ();
  else
  algorithm
    Error.addInternalError("Unsupported SimCodeFunction.Function type\n", sourceInfo());
    fail();
  then ();
  end match;

  stateTerminate(-1, MidCode.RETURN(), state);

  midfunc := MidCode.FUNCTION(name=path,
                              locals=DoubleEnded.toListAndClear(state.locals),
                              localBufs=DoubleEnded.toListAndClear(state.localBufs),
                              localBufPtrs=DoubleEnded.toListAndClear(state.localBufPtrs),
                              inputs=DoubleEnded.toListAndClear(inputs),
                              outputs=DoubleEnded.toListAndClear(outputs),
                              body=DoubleEnded.toListAndClear(state.blocks),
                              entryId=labelFirst,
                              exitId=GenBlockId());
  midfunc := MidToMid.longJmpGoto(midfunc);
end DAEFunctionToMid;

function StmtsToMid
  input list<DAE.Statement> daestmts;
  input State state;
algorithm
  () := match daestmts
  local
    DAE.Statement stmt;
    list<DAE.Statement> tail;
  case {} then ();
  case stmt::tail
    algorithm
      () := match stmt
      local
        DAE.Exp exp1;
        DAE.Exp exp;
        DAE.ComponentRef cref;
        list<DAE.Exp> expLst;
        MidCode.Var varCref;
        MidCode.Var varArray;
        MidCode.Var varIndex;
        MidCode.Var varValue;
        MidCode.Var varCondition;
        MidCode.Var varMessage;
        MidCode.Var varLevel;
        MidCode.Var varRHS;
        Integer labelBody;
        Integer labelNext;
        Integer labelCondition;
        DAE.Else else_;
        DoubleEnded.MutableList<MidCode.OutVar> outvars;
        String iter;
      case DAE.STMT_ASSIGN(_, exp1 as DAE.CREF(__), exp, _)
      algorithm
        cref := ComponentReferenceBasics.crefLastCref(exp1.componentRef); //gå runt CREF_QUAL tills vidare
        varCref := CrefToMidVar(cref,state);

        stateAddStmt(MidCode.ASSIGN(varCref, ExpToMid(exp, state)), state);
      then ();
      case DAE.STMT_ASSIGN(_, exp1 as DAE.ASUB(__), exp, _)
      algorithm
        varArray := RValueToVar(ExpToMid(exp1.exp, state), state);
        varIndex := match exp1.sub
          local
            DAE.Exp indexexp;
          case {DAE.INDEX(indexexp)} then RValueToVar(ExpToMid(indexexp, state), state);
        end match;
        varValue := RValueToVar(ExpToMid(exp, state), state);

        labelNext := GenBlockId();
        stateTerminate(labelNext, MidCode.CALL(Absyn.IDENT("arrayUpdate"), true, {varArray, varIndex, varValue}, {}, labelNext), state);
      then ();
      case DAE.STMT_ASSIGN(__)
      algorithm
        Error.addInternalError("DAE.STMT_ASSIGN to Mid conversion failed " + ExpressionDump.dumpExpStr(stmt.exp1,0) + "\n", sourceInfo());
      then fail();
      case DAE.STMT_TUPLE_ASSIGN(_, expLst, exp, _)
      algorithm
        outvars := DoubleEnded.fromList({});
        for exp1 in expLst loop
          () := match exp1
            case DAE.CREF(DAE.WILD())
            algorithm
              DoubleEnded.push_back(outvars, MidCode.OUT_WILD());
            then ();
            case DAE.CREF(__)
            algorithm
              varCref := CrefToMidVar(exp1.componentRef, state);
              DoubleEnded.push_back(outvars, MidCode.OUT_VAR(varCref));
            then ();
            else
            algorithm
              Error.addInternalError("outvars convertion failed " + ExpressionDump.dumpExpStr(exp1,0) + "\n", sourceInfo());
            then fail();
          end match;
        end for;
        () := match exp
        case DAE.CALL(__)
        algorithm
          CallToMid(exp, DoubleEnded.toListAndClear(outvars), state);
        then ();
        end match;
      then ();
      case DAE.STMT_IF(__)
      algorithm
        IfToMid(stmt.exp, stmt.statementLst, stmt.else_, state);
      then ();
      case DAE.STMT_WHILE(__)
      algorithm
        labelCondition := GenBlockId();
        labelBody := GenBlockId();
        labelNext := GenBlockId();

        Mutable.update(state.continuejumps, labelCondition :: Mutable.access(state.continuejumps));
        Mutable.update(state.breakjumps, labelNext :: Mutable.access(state.breakjumps));

        stateTerminate(labelCondition, MidCode.GOTO(labelCondition), state);

        varCondition := RValueToVar(ExpToMid(stmt.exp, state), state);
        stateTerminate(labelBody, MidCode.BRANCH(varCondition, labelBody, labelNext), state);

        StmtsToMid(stmt.statementLst, state);
        stateTerminate(labelNext, MidCode.GOTO(labelCondition), state);

        Mutable.update(state.continuejumps, listRest(Mutable.access(state.continuejumps)));
        Mutable.update(state.breakjumps, listRest(Mutable.access(state.breakjumps)));

      then ();
      case DAE.STMT_FOR(__)
      algorithm
        ForToMid(stmt.type_, stmt.iter, stmt.range, stmt.statementLst, state);
      then ();
      case DAE.STMT_BREAK(_)
      algorithm
        labelNext := GenBlockId();
        stateTerminate(labelNext, MidCode.GOTO(listHead(Mutable.access(state.breakjumps))), state);
      then ();
      case DAE.STMT_CONTINUE(_)
      algorithm
        labelNext := GenBlockId();
        stateTerminate(labelNext, MidCode.GOTO(listHead(Mutable.access(state.continuejumps))), state);
      then ();
      case DAE.STMT_RETURN(_)
      algorithm
        labelNext := GenBlockId();
        stateTerminate(labelNext, MidCode.RETURN(), state);
      then ();
      case DAE.STMT_NORETCALL(__)
      algorithm
        () := match stmt.exp
          case DAE.CALL(__)
          algorithm
            CallToMid(stmt.exp, {}, state);
          then ();
        end match;
      then ();
      case DAE.STMT_ASSERT(__)
      algorithm
        varCondition := RValueToVar(ExpToMid(stmt.cond, state), state);
        varMessage := RValueToVar(ExpToMid(stmt.msg, state), state);
        varLevel := RValueToVar(ExpToMid(stmt.level, state), state);

        labelNext := GenBlockId();

        stateTerminate(labelNext, MidCode.ASSERT(varCondition, varMessage, varLevel, labelNext), state);
      then ();
      case DAE.STMT_TERMINATE(__)
      algorithm
        varMessage := RValueToVar(ExpToMid(stmt.msg, state), state);

        labelNext := GenBlockId();

        stateTerminate(labelNext, MidCode.TERMINATE(varMessage), state);
      then ();
      else
      algorithm
        Error.addInternalError("DAE.Statement to Mid conversion failed " + DAEDump.ppStatementStr(stmt), sourceInfo());
      then fail();

      end match;

      StmtsToMid(tail, state);
    then ();
  end match;
end StmtsToMid;

function ExpToMid
  input DAE.Exp exp;
  input State state;
  output MidCode.RValue rval;
algorithm
  rval := match exp
  local
    MidCode.Var varExp;
    MidCode.Var varExp2;
    MidCode.Var varCref;
    MidCode.Var varCar;
    MidCode.Var varCdr;
    MidCode.Var varTmp;
    MidCode.BinaryOp binop;
    MidCode.UnaryOp unop;
    DAE.Exp exp1;
    DAE.Exp exp2;
    DAE.Exp exp3;
    DAE.Operator operator;
    DAE.Type ty;
    DAE.ComponentRef cref;
    Integer labelBody;
    Integer labelElse;
    Integer labelNext;
    Integer index;
    Integer numTailTypes;
    MidCode.Terminator terminator;
    list<DAE.Exp> expLst;
    DoubleEnded.MutableList<MidCode.Var> values;
    list<MidCode.OutVar> outvars;
    DAE.CallAttributes callattrs;
    list<DAE.Subscript> subscripts;
    MidCode.RValue rvalue;
  case DAE.ICONST(__) then MidCode.LITERALINTEGER(exp.integer);
  case DAE.ENUM_LITERAL(__) then MidCode.LITERALINTEGER(exp.index);
  case DAE.RCONST(__) then MidCode.LITERALREAL(exp.real);
  case DAE.SCONST(__) then MidCode.LITERALSTRING(exp.string);
  case DAE.SHARED_LITERAL(__) then ExpToMid(exp.exp, state); //don't bother with shared support yet
  case DAE.BOX(__)
  algorithm
    varExp := RValueToVar(ExpToMid(exp.exp, state), state);
  then MidCode.UNARYOP(MidCode.BOX(), varExp);
  case DAE.UNBOX(__)
  algorithm
    varExp := RValueToVar(ExpToMid(exp.exp, state), state);
  then MidCode.UNARYOP(MidCode.UNBOX(), varExp);
  case DAE.BCONST(__) then MidCode.LITERALBOOLEAN(exp.bool);
  case DAE.METARECORDCALL(_, expLst, _, _, _)
  algorithm
    values := DoubleEnded.fromList({});
    for exp in expLst loop
      varExp := RValueToVar(ExpToMid(exp, state), state);
      DoubleEnded.push_back(values, varExp);
    end for;
  then MidCode.LITERALMETATYPE(DoubleEnded.toListAndClear(values), Types.complicateType(Expression.typeof(exp)));
  case DAE.CREF(cref, _)
  algorithm
    varCref := CrefToMidVar(cref, state);

    rvalue := match GetCrefIndexVar(cref, state)
      local
        MidCode.Var indexvar;
      case NONE() then MidCode.VARIABLE(varCref);
      case SOME(indexvar)
      algorithm
        labelNext := GenBlockId();

        varTmp := GenTmpVar(Types.complicateType(Expression.typeof(exp)),state);

        stateTerminate(labelNext,
          MidCode.CALL(Absyn.IDENT("arrayGet"), true, {varCref,indexvar}, {MidCode.OUT_VAR(varTmp)}, labelNext),
          state);
      then MidCode.VARIABLE(varTmp);
    end match;
  then rvalue;
  case DAE.ASUB(exp1, subscripts)
  algorithm
    expLst := list(Expression.getSubscriptExp(sub) for sub in subscripts);
    varExp := RValueToVar(ExpToMid(exp1, state), state);
    varExp2 := match expLst
      local
        DAE.Exp indexexp;
      case {indexexp} then RValueToVar(ExpToMid(indexexp, state), state);
    end match;

    varTmp := GenTmpVar(Types.complicateType(Expression.typeof(exp)),state);

    labelNext := GenBlockId();

    stateTerminate(labelNext,
      MidCode.CALL(Absyn.IDENT("arrayGet"), true, {varExp, varExp2}, {MidCode.OUT_VAR(varTmp)}, labelNext),
      state);
  then MidCode.VARIABLE(varTmp);
  case DAE.TSUB(exp1 as DAE.CALL(_,_,callattrs), 1, _)
  algorithm
    /* stupid special case */
    (ty,numTailTypes) := match callattrs.ty
      local
        DAE.Type actualType;
        list<DAE.Type> tailTypes;
      case DAE.T_TUPLE(actualType::tailTypes) then (actualType, listLength(tailTypes));
      else fail();
    end match;

    varTmp := GenTmpVar(Types.complicateType(ty),state);

    outvars := {};
    for i in 1:numTailTypes loop
      outvars := MidCode.OUT_WILD() :: outvars;
    end for;
    outvars := MidCode.OUT_VAR(varTmp) :: outvars;
    CallToMid(exp1, outvars, state);
  then MidCode.VARIABLE(varTmp);
  case DAE.TSUB(__)
  algorithm
    varExp := RValueToVar(ExpToMid(exp.exp, state), state);
  then MidCode.METAFIELD(varExp, exp.ix, Types.complicateType(exp.ty));
  case DAE.RSUB(__)
  algorithm
    varExp := RValueToVar(ExpToMid(exp.exp, state), state);
  then MidCode.METAFIELD(varExp, exp.ix, Types.complicateType(exp.ty));
  case DAE.CAST(_, exp1)
  algorithm
    varExp := RValueToVar(ExpToMid(exp1, state), state);
  then MidCode.UNARYOP(MidCode.MOVE(), varExp); //TODO: return type?
  case DAE.LUNARY(_, exp1)
  algorithm
    varExp := RValueToVar(ExpToMid(exp1, state), state);
  then MidCode.UNARYOP(MidCode.NOT(), varExp);
  case DAE.LBINARY(exp1, operator, exp2)
  algorithm
    labelElse := GenBlockId();
    labelNext := GenBlockId();

    ty := match operator
      case DAE.AND(__) then operator.ty;
      case DAE.OR(__) then operator.ty;
    end match;
    varTmp := GenTmpVar(ty,state);

    terminator := match operator
      case DAE.AND(_) then MidCode.BRANCH(varTmp, labelElse, labelNext);
      case DAE.OR(_) then MidCode.BRANCH(varTmp, labelNext, labelElse);
    end match;

    stateAddStmt(MidCode.ASSIGN(varTmp, ExpToMid(exp1, state)), state);
    stateTerminate(labelElse, terminator, state);

    stateAddStmt(MidCode.ASSIGN(varTmp, ExpToMid(exp2, state)), state);
    stateTerminate(labelNext, MidCode.GOTO(labelNext), state);

  then MidCode.VARIABLE(varTmp);
  case DAE.UNARY(operator,exp1)
  algorithm
    unop := match operator
    case DAE.UMINUS(__) then MidCode.UMINUS();
    end match;

    varExp := RValueToVar(ExpToMid(exp1, state), state);
  then MidCode.UNARYOP(unop, varExp);
  case DAE.BINARY(exp1, operator, exp2)
  algorithm
    binop := match operator
    case DAE.ADD(__) then MidCode.ADD();
    case DAE.SUB(__) then MidCode.SUB();
    case DAE.MUL(__) then MidCode.MUL();
    case DAE.DIV(__) then MidCode.DIV();
    case DAE.POW(__) then MidCode.POW();
    end match;

    varExp := RValueToVar(ExpToMid(exp1, state), state);
    varExp2 := RValueToVar(ExpToMid(exp2, state), state);
  then MidCode.BINARYOP(binop, varExp, varExp2);
  case DAE.RELATION(exp1, operator, exp2, _, _)
  algorithm
    binop := match operator
      case DAE.LESS(__)      then MidCode.LESS();
      case DAE.LESSEQ(__)    then MidCode.LESSEQ();
      case DAE.GREATER(__)   then MidCode.GREATER();
      case DAE.GREATEREQ(__) then MidCode.GREATEREQ();
      case DAE.EQUAL(__)     then MidCode.EQUAL();
      case DAE.NEQUAL(__)    then MidCode.NEQUAL();
    end match;

    varExp := RValueToVar(ExpToMid(exp1, state), state);
    varExp2 := RValueToVar(ExpToMid(exp2, state), state);
  then MidCode.BINARYOP(binop, varExp, varExp2);
  case DAE.IFEXP(exp1, exp2, exp3)
  algorithm

    labelBody := GenBlockId();
    labelElse := GenBlockId();
    labelNext := GenBlockId();

    varExp := RValueToVar(ExpToMid(exp1, state), state);

    varTmp := GenTmpVar(Types.complicateType(Expression.typeof(exp2)),state);

    stateTerminate(labelBody, MidCode.BRANCH(varExp, labelBody, labelElse), state);

    stateAddStmt(MidCode.ASSIGN(varTmp, ExpToMid(exp2, state)), state);
    stateTerminate(labelElse, MidCode.GOTO(labelNext), state);

    stateAddStmt(MidCode.ASSIGN(varTmp, ExpToMid(exp3, state)), state);
    stateTerminate(labelNext, MidCode.GOTO(labelNext), state);
  then MidCode.VARIABLE(varTmp);
  case DAE.CALL(_, _, callattrs)
  algorithm
    varTmp := GenTmpVar(Types.complicateType(callattrs.ty),state);
    CallToMid(exp, {MidCode.OUT_VAR(varTmp)}, state);
  then MidCode.VARIABLE(varTmp);
  else
  algorithm
    Error.addInternalError("DAE.Exp to Mid conversion failed:\n" + ExpressionDump.dumpExpStr(exp,0) + "\n", sourceInfo());
  then fail();
  end match;
end ExpToMid;

function CallToMid
  input DAE.Exp call;
  input list<MidCode.OutVar> outvars;
  input State state;
algorithm
  //TODO: maybe handle isFunctionPointerCall/isImpure
  () := match call
  local
    Absyn.Path path;
    list<DAE.Exp> expLst;
    DAE.CallAttributes callattr;
    Integer labelNext;
    DoubleEnded.MutableList<MidCode.Var> inputs;
    MidCode.Var var1;
  case DAE.CALL(path, expLst, callattr)
  algorithm
    labelNext := GenBlockId();

    inputs := DoubleEnded.fromList({});
    for exp1 in expLst loop
      var1 := RValueToVar(ExpToMid(exp1, state), state);
      DoubleEnded.push_back(inputs, var1);
    end for;

    stateTerminate(labelNext,
                    MidCode.CALL(path,callattr.builtin,DoubleEnded.toListAndClear(inputs),outvars,labelNext),
                    state);

  then ();
  end match;
end CallToMid;

function ForToMid
  input DAE.Type type_;
  input String iter;
  input DAE.Exp range;
  input list<DAE.Statement> daestmtLst;
  input State state;
protected
  MidCode.Var varCref;
  MidCode.Var varCondition;
  Integer labelCondition;
  Integer labelStep;
  Integer labelBody;
  Integer labelNext;
algorithm
  varCref := CrefToMidVar(DAE.CREF_IDENT(iter, type_, {}), state);
  DoubleEnded.push_back(state.locals, varCref);

  labelCondition := GenBlockId();
  labelStep := GenBlockId();
  labelBody := GenBlockId();
  labelNext := GenBlockId();

  Mutable.update(state.continuejumps, labelStep :: Mutable.access(state.continuejumps));
  Mutable.update(state.breakjumps, labelNext :: Mutable.access(state.breakjumps));

  varCondition := GenTmpVar(DAE.T_BOOL_DEFAULT,state);

  () := match range
    local
      DAE.Exp start;
      Option<DAE.Exp> step;
      DAE.Exp stop;
      MidCode.Var varRange;
      MidCode.Var varFirst;
      MidCode.Var varIter;
      MidCode.Var varLast;
      MidCode.Var varStep;
      Integer labelBody2;
      Integer labelCondition2;
      MidCode.RValue rvalueStep;
    case DAE.RANGE(_, start, step, stop)
    algorithm
      labelCondition2 := GenBlockId();

      varFirst := GenTmpVar(DAE.T_INTEGER_DEFAULT,state);
      varIter := GenTmpVar(DAE.T_INTEGER_DEFAULT,state);
      varLast := GenTmpVar(DAE.T_INTEGER_DEFAULT,state);
      varStep := GenTmpVar(DAE.T_INTEGER_DEFAULT,state);

      stateAddStmt(MidCode.ASSIGN(varFirst, ExpToMid(start, state)), state);
      stateAddStmt(MidCode.ASSIGN(varIter, ExpToMid(start, state)), state);
      stateAddStmt(MidCode.ASSIGN(varLast, ExpToMid(stop, state)), state);

      rvalueStep := match step
        local
          DAE.Exp stepexp;
        case NONE() then MidCode.LITERALINTEGER(1);
        case SOME(stepexp) then ExpToMid(stepexp, state);
      end match;

      stateAddStmt(MidCode.ASSIGN(varStep, rvalueStep), state);
      stateTerminate(labelCondition, MidCode.GOTO(labelCondition), state);

      stateTerminate(labelCondition2,
        MidCode.CALL(Absyn.IDENT("in_range_integer"), true, {varIter, varFirst, varLast}, {MidCode.OUT_VAR(varCondition)}, labelCondition2),
        state);

      stateTerminate(labelBody, MidCode.BRANCH(varCondition, labelBody, labelNext), state);

      stateAddStmt(MidCode.ASSIGN(varCref, MidCode.VARIABLE(varIter)), state);
      StmtsToMid(daestmtLst, state);
      stateTerminate(labelStep, MidCode.GOTO(labelStep), state);

      stateAddStmt(MidCode.ASSIGN(varIter, MidCode.BINARYOP(MidCode.ADD(), varIter, varStep)), state);
      stateTerminate(labelNext, MidCode.GOTO(labelCondition), state);
    then ();
    else
      algorithm
      varRange := RValueToVar(ExpToMid(range, state), state);
      Error.addInternalError("unknown for type " + DAEDump.daeTypeStr(varRange.ty) + "\n", sourceInfo());
    then fail();
  end match;

  Mutable.update(state.continuejumps, listRest(Mutable.access(state.continuejumps)));
  Mutable.update(state.breakjumps, listRest(Mutable.access(state.breakjumps)));
end ForToMid;

function IfToMid
  input DAE.Exp exp;
  input list<DAE.Statement> daestmtLst;
  input DAE.Else else_;
  input State state;
protected
  Integer labelBody;
  Integer labelElse;
  Integer labelNext;
  MidCode.Var var1;
algorithm
  labelBody := GenBlockId();
  labelElse := GenBlockId();
  labelNext := GenBlockId();

  var1 := RValueToVar(ExpToMid(exp, state), state);

  stateTerminate(labelBody, MidCode.BRANCH(var1, labelBody, labelElse), state);

  StmtsToMid(daestmtLst, state);
  stateTerminate(labelElse, MidCode.GOTO(labelNext), state);

  () := match else_
  local
    DAE.Exp subexp;
    list<DAE.Statement> subdaestmtLst;
    DAE.Else subelse;
  case DAE.NOELSE() then ();
  case DAE.ELSEIF(subexp, subdaestmtLst, subelse)
  algorithm
    IfToMid(subexp, subdaestmtLst, subelse, state);
  then ();
  case DAE.ELSE(subdaestmtLst)
  algorithm
    StmtsToMid(subdaestmtLst, state);
  then ();
  end match;

  stateTerminate(labelNext, MidCode.GOTO(labelNext), state);
end IfToMid;


function stateGetCurrentLabel
  input State state;
  output Integer label;
algorithm
  label := Mutable.access(state.blockid);
end stateGetCurrentLabel;

function stateSetCurrentLabel
  input Integer label;
  input State state;
algorithm
  Mutable.update(state.blockid, label);
end stateSetCurrentLabel;

function stateAddStmt
  input MidCode.Stmt stmt;
  input State state;
algorithm
  DoubleEnded.push_back(state.stmts, stmt);
end stateAddStmt;

function stateTerminate
  input Integer newLabel;
  input MidCode.Terminator terminator;
  input State state;
protected
  MidCode.Block block_;
algorithm
  block_ := MidCode.BLOCK(stateGetCurrentLabel(state),
                          DoubleEnded.toListAndClear(state.stmts),
                          terminator);
  DoubleEnded.push_back(state.blocks, block_);

  stateSetCurrentLabel(newLabel, state);
end stateTerminate;

annotation(__OpenModelica_Interface="backend_tools");

end DAEToMid;

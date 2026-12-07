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

encapsulated package Ceval
" file:        Ceval.mo
  package:     Ceval
  description: Constant propagation of expressions


  This module handles constant propagation (or evaluation)
  When elaborating expressions, in the Static module, expressions are checked to
  find out its type. It also checks whether the expressions are constant and the function
  ceval in this module will then evaluate the expression to a constant value, defined
  in the Values module.

  Input:
    Variables: The variables that the expression can refer to
    Exp: Expression to check for constant evaluation
    Bool flag determines whether the current instantiation is implicit
    InteractiveSymbolTable is optional, and used in interactive mode, e.g. from OMShell

  Output:
    Value: The evaluated value
    InteractiveSymbolTable: Modified symbol table
    Subscript list : Evaluates subscripts and generates constant expressions."

public import Absyn;
public import AbsynUtil;
public import DAE;
public import UnorderedMap;
public import Values;
public import AvlTreePathFunction;

// protected imports
protected
protected import BackendCevalInterface;
protected import ComponentReference;
protected import ComponentReferenceBasics;
protected import Config;
protected import Debug;
protected import Error;
protected import Expression;
protected import ExpressionBasics;
protected import ExpressionDump;
protected import ExpressionSimplify;
protected import Flags;
protected import List;
protected import Print;
protected import System;
protected import Types;
protected import Util;
protected import ValuesDump;
protected import ValuesUtil;
protected import Global;
protected import MetaModelica.Dangerous.listReverseInPlace;

public uniontype Variable
  record VARIABLE
    DAE.Type ty;
    Option<Values.Value> value "NONE() until the variable has a value.";
  end VARIABLE;
end Variable;

public uniontype Variables
  "The variables that an expression can refer to: the variables of the
   function that CevalFunction evaluates and the iterators of reductions.
   Calls are evaluated with the functions in the function tree."
  record VARIABLES
    String scope "For messages.";
    UnorderedMap<String, Variable> variables;
    AvlTreePathFunction.Tree functions;
  end VARIABLES;
end Variables;

public function noVariables
  input AvlTreePathFunction.Tree functions = AvlTreePathFunction.Tree.EMPTY();
  output Variables variables = newVariables("<global scope>", functions);
end noVariables;

public function newVariables
  input String scope;
  input AvlTreePathFunction.Tree functions;
  output Variables variables =
    VARIABLES(scope, UnorderedMap.new<Variable>(stringHashDjb2, stringEq), functions);
end newVariables;

public function addVariable
  "Adds a variable, or replaces the variable with the same name."
  input String name;
  input DAE.Type ty;
  input Option<Values.Value> value;
  input Variables variables;
algorithm
  UnorderedMap.add(name, VARIABLE(ty, value), variables.variables);
end addVariable;

public function lookupVariable
  "Fails if there is no variable with the name."
  input String name;
  input Variables variables;
  output Variable variable = UnorderedMap.getOrFail(name, variables.variables);
end lookupVariable;

public function saveVariables
  "Returns the variables with the given names, for restoreVariables."
  input list<String> names;
  input Variables variables;
  output list<tuple<String, Option<Variable>>> saved =
    list((name, UnorderedMap.get(name, variables.variables)) for name in names);
end saveVariables;

public function restoreVariables
  "Undoes the changes to the variables that saveVariables saved."
  input list<tuple<String, Option<Variable>>> saved;
  input Variables variables;
protected
  String name;
  Option<Variable> var;
algorithm
  for s in listReverse(saved) loop
    (name, var) := s;
    if isSome(var) then
      UnorderedMap.add(name, Util.getOption(var), variables.variables);
    else
      UnorderedMap.remove(name, variables.variables);
    end if;
  end for;
end restoreVariables;

public function ceval "
  This function is used when the value of a constant expression is
  needed.  It takes an environment and an expression and calculates
  its value.
  The third argument indicates whether the evaluation is performed in the
  interactive environment (implicit instantiation), in which case function
  calls are evaluated.
  The last argument is an optional dimension."
  input Variables inEnv;
  input DAE.Exp inExp;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg = Absyn.MSG(Absyn.dummyInfo);
  input Integer numIter = 0 "Maximum recursion depth";
  output Values.Value outValue;
algorithm
  outValue := cevalWork1(inEnv,inExp,inBoolean,inMsg,numIter,numIter > Global.recursionDepthLimit);
end ceval;

protected function cevalWork1
  input Variables inEnv;
  input DAE.Exp inExp;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter "Maximum recursion depth";
  input Boolean iterReached;
  output Values.Value outValue;
algorithm
  outValue := match (inMsg, iterReached)
    local
      SourceInfo info;
      String str1,str2;
    case (_, false)
      algorithm
        outValue := cevalWork2(inEnv,inExp,inBoolean,inMsg,numIter);
      then outValue;
    case (Absyn.MSG(info=info), true)
      algorithm
        str1 := intString(Global.recursionDepthLimit);
        str2 := ExpressionBasics.printExpStr(inExp);
        Error.addSourceMessage(Error.RECURSION_DEPTH_WARNING, {str1,str2,inEnv.scope}, info);
      then fail();
  end match;
end cevalWork1;

protected function cevalWork2 "
  This function is used when the value of a constant expression is
  needed.  It takes an environment and an expression and calculates
  its value.
  The third argument indicates whether the evaluation is performed in the
  interactive environment (implicit instantiation), in which case function
  calls are evaluated.
  The last argument is an optional dimension."
  input Variables inEnv;
  input DAE.Exp inExp;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;

  partial function ReductionOperator
    input Values.Value v1;
    input Values.Value v2;
    output Values.Value res;
  end ReductionOperator;
algorithm
  outValue:=
  matchcontinue (inEnv, inExp, inBoolean, inMsg)
    local
      Integer i,indx,index;
      Real lhvReal,rhvReal,sum,r;
      String str,lhvStr,rhvStr,s,foldName,resultName;
      Boolean impl,b,b_1,lhvBool,rhvBool,resBool;
      Variables env;
      Absyn.Msg msg;
      list<Values.Value> es_1,elts,vallst,vlst1,vlst2,reslst,aval,rhvals,lhvals,arr,arr_1,ivals,rvals,vals;
      list<DAE.Exp> es,expl;
      list<list<DAE.Exp>> expll;
      Values.Value v,newval,value,sval,elt1,elt2,v_1,lhs_1,rhs_1,resVal,lhvVal,rhvVal;
      DAE.Exp lh,rh,e,lhs,rhs,e1,e2,cond;
      Absyn.Path funcpath, name;
      DAE.Operator relop;
      DAE.Exp expExp;
      list<Integer> dims;
      DAE.Dimensions arrayDims;
      DAE.ComponentRef cr;
      list<String> fieldNames, n, names;
      DAE.Exp daeExp;
      Absyn.Path path;
      Option<Values.Value> ov;
      Option<DAE.Exp> foldExp;
      DAE.Type ty;
      list<DAE.Type> tys;
      DAE.ReductionIterators iterators;
      list<list<Values.Value>> valMatrix;
      SourceInfo info;
      list<String> comp;
      Absyn.ReductionIterType iterType;
      list<DAE.Subscript> subs;
      list<tuple<String, Option<Variable>>> saved;

    case (_, DAE.ICONST(integer = i), _, _) then Values.INTEGER(i);

    case (_, DAE.RCONST(real = r), _, _) then Values.REAL(r);

    case (_, DAE.SCONST(string = s), _, _) then Values.STRING(s);

    case (_, DAE.BCONST(bool = b), _, _) then Values.BOOL(b);

    case (_, DAE.ENUM_LITERAL(name = name, index = i), _, _)
      then Values.ENUM_LITERAL(name, i);

    case (env, DAE.ARRAY(array = es, ty = DAE.T_ARRAY(dims = arrayDims)), impl, msg)
      algorithm
        es_1 := cevalList(env, es, impl, msg, numIter);
        v :=
        matchcontinue()
          case ()
            algorithm
              dims := List.map(arrayDims, Expression.dimensionSize);
              v := Values.ARRAY(es_1,dims);
            then v;
          else
            algorithm
              v := ValuesMake.makeArray(es_1);
            then
              v;
        end matchcontinue;
      then
        v;

    // annotation(Icon(graphics))
    case (env, DAE.ARRAY(array = es, ty = DAE.T_UNKNOWN()), impl, msg)
      guard Config.getGraphicsExpMode() and Config.getEvaluateParametersInAnnotations()
      algorithm
        es_1 := cevalList(env, es, impl, msg, numIter);
        v :=
        matchcontinue()
          case ()
            algorithm
              dims := {1};
              v := Values.ARRAY(es_1,dims);
            then v;
          else
            algorithm
              v := ValuesMake.makeArray(es_1);
            then
              v;
        end matchcontinue;
      then
        v;

    case (env, DAE.MATRIX(matrix = expll, ty = DAE.T_ARRAY(dims = arrayDims)), impl, msg)
      algorithm
        dims := List.map(arrayDims, Expression.dimensionSize);
        elts := cevalMatrixElt(env, expll, impl,msg,numIter+1);
      then
        Values.ARRAY(elts,dims);

    case (env, DAE.BOX(exp=e1), impl, msg)
      algorithm
        v := ceval(env,e1,impl,msg,numIter+1);
      then
        v;

    case (env, DAE.UNBOX(exp=e1), impl, msg)
      algorithm
        v := ceval(env,e1,impl,msg,numIter+1);
      then
        v;

    case (_, DAE.CREF(ty = DAE.T_FUNCTION_REFERENCE_VAR()), _, _)
      then
        fail();

    case (env, DAE.METARECORDCALL(path=funcpath,args=expl,fieldNames=fieldNames,index=index), impl, msg)
      algorithm
        vallst := cevalList(env, expl, impl, msg,numIter);
      then Values.RECORD(funcpath,vallst,fieldNames,index);

    case (env, DAE.TUPLE(expl), impl, msg)
      algorithm
        vallst := cevalList(env, expl, impl, msg,numIter);
      then Values.TUPLE(vallst);

    case (env, DAE.CREF(componentRef = cr), (false), msg)
      algorithm
        v := cevalCref(env, cr, false, msg, numIter+1) "When in interactive mode, always evaluate crefs, i.e non-implicit mode.." ;
      then
        v;

    case (env, DAE.CREF(componentRef = cr), impl, msg)
      algorithm
        v := cevalCref(env, cr, impl,msg,numIter+1);
      then
        v;

    // Evaluates for build in types. ADD, SUB, MUL, DIV for Reals and Integers.
    case (env, expExp, impl, msg)
      algorithm
        v := cevalBuiltin(env, expExp, impl, msg,numIter+1);
      then
        v;

    // ceval smooth(0, expr) -> expr
    case (env, (DAE.CALL(path=funcpath, expLst={DAE.ICONST(0), expExp}, attr=DAE.CALL_ATTR(isImpure=false))), impl, msg)
      algorithm
        Absyn.IDENT("smooth") := AbsynUtil.makeNotFullyQualified(funcpath);
        value := ceval(env,expExp,impl,msg,numIter+1);
      then
        value;

    // adrpo: TODO! this needs more work as if we don't have a symtab we run into unloading of dlls problem
    // lochel: do not evaluate impure function calls
    case (env, (e as DAE.CALL(path=funcpath, expLst=expl, attr=DAE.CALL_ATTR(isImpure=false))), impl, msg)
      algorithm
        // do not handle Connection.isRoot here!
        false := AbsynUtil.pathEqual(Absyn.QUALIFIED("Connection",Absyn.IDENT("isRoot")), funcpath);
        // do not roll back errors generated by evaluating the arguments
        vallst := cevalList(env, expl, impl, msg,numIter);
        newval:= BackendCevalInterface.cevalCallFunction(env.functions, e, vallst, impl, msg, numIter+1);
      then
        newval;

    // Cast of records  (Check done by static, so ok to just evaluate the expression and return)
    case(env, DAE.CAST(ty = ty,exp = e), impl, msg)
      algorithm
        true := Types.isRecord(ty);
        value := ceval(env, e, impl, msg, numIter+1);
      then value;

    case (_, e as DAE.CALL(), _, _)
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Ceval.ceval DAE.CALL failed: ");
        str := ExpressionBasics.printExpStr(e);
        Debug.traceln(str);
      then
        fail();

    case (env, DAE.RECORD(path=funcpath, exps=expl, comp = fieldNames), impl, msg)
      algorithm
        vallst := cevalList(env, expl, impl, msg,numIter);
      then
        Values.RECORD(funcpath,vallst,fieldNames,-1);

    // Strings
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.ADD(ty = DAE.T_STRING()),exp2 = rh), impl, msg)
      algorithm
        Values.STRING(lhvStr) := ceval(env, lh, impl, msg,numIter);
        Values.STRING(rhvStr) := ceval(env, rh, impl, msg,numIter);
        str := stringAppend(lhvStr, rhvStr);
      then
        Values.STRING(str);

    // Numerical
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.ADD(ty = DAE.T_REAL()),exp2 = rh), impl, msg)
      algorithm
        Values.REAL(lhvReal) := ceval(env, lh, impl, msg,numIter);
        Values.REAL(rhvReal) := ceval(env, rh, impl, msg,numIter);
        sum := lhvReal + rhvReal;
      then
        Values.REAL(sum);

    // Array addition
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.ADD_ARR(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(vlst1,dims) := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(vlst2,_) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.addElementwiseArrayelt(vlst1, vlst2);
      then
        Values.ARRAY(reslst,dims);

    // Array subtraction
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.SUB_ARR(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(vlst1,dims) := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(vlst2,_) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.subElementwiseArrayelt(vlst1, vlst2);
      then
        Values.ARRAY(reslst,dims);

    // Array multiplication
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL_ARR(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(vlst1,dims) := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(vlst2,_) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.mulElementwiseArrayelt(vlst1, vlst2);
      then
        Values.ARRAY(reslst,dims);

    // Array division
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.DIV_ARR(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(vlst1,dims) := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(vlst2,_) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.divElementwiseArrayelt(vlst1, vlst2);
      then
        Values.ARRAY(reslst,dims);

    // Array power
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.POW_ARR2(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(vlst1,dims) := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(vlst2,_) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.powElementwiseArrayelt(vlst1, vlst2);
      then
        Values.ARRAY(reslst,dims);

    // Array multipled scalar
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL_ARRAY_SCALAR(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, rh, impl, msg,numIter);
        Values.ARRAY(aval,dims) := ceval(env, lh, impl, msg,numIter);
        reslst := ValuesUtil.multScalarArrayelt(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // Array add scalar
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.ADD_ARRAY_SCALAR(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, rh, impl, msg,numIter);
        Values.ARRAY(aval,dims) := ceval(env, lh, impl, msg,numIter);
        reslst := ValuesUtil.addScalarArrayelt(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // Array subtract scalar
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.SUB_SCALAR_ARRAY(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(aval,dims) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.subScalarArrayelt(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // Array power scalar
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.POW_SCALAR_ARRAY(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(aval,dims) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.powScalarArrayelt(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // Array power scalar
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.POW_ARRAY_SCALAR(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, rh, impl, msg,numIter);
        Values.ARRAY(aval,dims) := ceval(env, lh, impl, msg,numIter);
        reslst := ValuesUtil.powArrayeltScalar(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // scalar div array
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.DIV_SCALAR_ARRAY(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, lh, impl, msg,numIter);
        Values.ARRAY(aval,dims) := ceval(env, rh, impl, msg,numIter);
        reslst := ValuesUtil.divScalarArrayelt(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // array div scalar
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.DIV_ARRAY_SCALAR(),exp2 = rh), impl, msg)
      algorithm
        sval := ceval(env, rh, impl, msg,numIter+1);
        Values.ARRAY(aval,dims) := ceval(env, lh, impl, msg,numIter);
        reslst := ValuesUtil.divArrayeltScalar(sval, aval);
      then
        Values.ARRAY(reslst,dims);

    // scalar multiplied array
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL_SCALAR_PRODUCT(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(valueLst = rhvals) := ceval(env, rh, impl, msg,numIter);
        Values.ARRAY(valueLst = lhvals) := ceval(env, lh, impl, msg,numIter);
        resVal := ValuesUtil.multScalarProduct(rhvals, lhvals);
      then
        resVal;

    // array multipled array
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL_MATRIX_PRODUCT(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(valueLst = (lhvals as (elt1 :: _))) := ceval(env, lh, impl, msg,numIter) "{{..}..{..}}  {...}" ;
        Values.ARRAY(valueLst = (rhvals as (elt2 :: _))) := ceval(env, rh, impl, msg,numIter);
        true := ValuesUtil.isArray(elt1);
        false := ValuesUtil.isArray(elt2);
        resVal := ValuesUtil.multScalarProduct(lhvals, rhvals);
      then
        resVal;

    // array multiplied array
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL_MATRIX_PRODUCT(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY(valueLst = (rhvals as (elt1 :: _))) := ceval(env, rh, impl, msg,numIter) "{...}  {{..}..{..}}" ;
        Values.ARRAY(valueLst = (lhvals as (elt2 :: _))) := ceval(env, lh, impl, msg,numIter);
        true := ValuesUtil.isArray(elt1);
        false := ValuesUtil.isArray(elt2);
        resVal := ValuesUtil.multScalarProduct(lhvals, rhvals);
      then
        resVal;

    // array multiplied array
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL_MATRIX_PRODUCT(),exp2 = rh), impl, msg)
      algorithm
        Values.ARRAY((rhvals as (elt1 :: _)),_) := ceval(env, rh, impl, msg,numIter+1) "{{..}..{..}}  {{..}..{..}}" ;
        Values.ARRAY((lhvals as (elt2 :: _)),_) := ceval(env, lh, impl, msg,numIter+1);
        true := ValuesUtil.isArray(elt1);
        true := ValuesUtil.isArray(elt2);
        vallst := ValuesUtil.multMatrix(lhvals, rhvals);
      then
        ValuesMake.makeArray(vallst);

    //POW (integer or real)
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.POW(),exp2 = rh), impl, msg)
      algorithm
        lhvVal := ceval(env, lh, impl, msg,numIter);
        rhvVal := ceval(env, rh, impl, msg,numIter);
        resVal := ValuesUtil.safeIntRealOp(lhvVal, rhvVal, Values.POWOP());
      then
        resVal;

    //MUL (integer or real)
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.MUL(),exp2 = rh), impl, msg)
      algorithm
        lhvVal := ceval(env, lh, impl, msg,numIter);
        rhvVal := ceval(env, rh, impl, msg,numIter);
        resVal := ValuesUtil.safeIntRealOp(lhvVal, rhvVal, Values.MULOP());
      then
        resVal;

    //DIV (integer or real)
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.DIV(),exp2 = rh), impl, msg)
      algorithm
        lhvVal := ceval(env, lh, impl, msg,numIter);
        rhvVal := ceval(env, rh, impl, msg,numIter);
        resVal := ValuesUtil.safeIntRealOp(lhvVal, rhvVal, Values.DIVOP());
      then
        resVal;

    //DIV (handle div by zero)
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.DIV(), exp2 = rh), impl, msg as Absyn.MSG(info = info))
      algorithm
        lhvVal := ceval(env, rh, impl, msg,numIter);
        true := ValuesUtil.isZero(lhvVal);
        lhvStr := ExpressionBasics.printExpStr(lh);
        rhvStr := ExpressionBasics.printExpStr(rh);
        Error.addSourceMessage(Error.DIVISION_BY_ZERO, {lhvStr,rhvStr}, info);
      then
        fail();

    //ADD (integer or real)
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.ADD(),exp2 = rh), impl, msg)
      algorithm
        lhvVal := ceval(env, lh, impl, msg,numIter);
        rhvVal := ceval(env, rh, impl, msg,numIter);
        resVal := ValuesUtil.safeIntRealOp(lhvVal, rhvVal, Values.ADDOP());
      then
        resVal;

    //SUB (integer or real)
    case (env, DAE.BINARY(exp1 = lh,operator = DAE.SUB(),exp2 = rh), impl, msg)
      algorithm
        lhvVal := ceval(env, lh, impl, msg,numIter);
        rhvVal := ceval(env, rh, impl, msg,numIter);
        resVal := ValuesUtil.safeIntRealOp(lhvVal, rhvVal, Values.SUBOP());
      then
        resVal;

    //  unary minus of array
    case (env, DAE.UNARY(operator = DAE.UMINUS_ARR(),exp = daeExp), impl, msg)
      algorithm
        Values.ARRAY(arr,dims) := ceval(env, daeExp, impl, msg,numIter+1);
        arr_1 := List.map(arr, ValuesUtil.valueNeg);
      then
        Values.ARRAY(arr_1,dims);

    // unary minus of expression
    case (env, DAE.UNARY(operator = DAE.UMINUS(),exp = daeExp), impl, msg)
      algorithm
        v := ceval(env, daeExp, impl, msg,numIter+1);
        v_1 := ValuesUtil.valueNeg(v);
      then
        v_1;

    // Logical lhs AND rhs (handle lhs = false)
    case (env, DAE.LBINARY(exp1 = lh,operator = DAE.AND(_),exp2 = rh), impl, msg)
      algorithm
        Values.BOOL(lhvBool) := ceval(env, lh, impl, msg,numIter);
        if not lhvBool then
          v := Values.BOOL(false);
        else
          Values.BOOL(rhvBool) := ceval(env, rh, impl, msg,numIter);
          resBool := boolAnd(lhvBool, rhvBool);
          v := Values.BOOL(resBool);
        end if;
      then
        v;

    // lhs OR rhs (handle lhs = true)
    case (env, DAE.LBINARY(exp1 = lh,operator = DAE.OR(_),exp2 = rh), impl, msg)
      algorithm
        Values.BOOL(lhvBool) := ceval(env, lh, impl, msg, numIter);
        if lhvBool then
          v := Values.BOOL(true);
        else
          Values.BOOL(rhvBool) := ceval(env, rh, impl,  msg, numIter);
          resBool := boolOr(lhvBool, rhvBool);
          v := Values.BOOL(resBool);
        end if;
      then
        v;

    // Special case for a boolean expression like if( expression or ARRAY_IDEX_OUT_OF_BOUNDS_ERROR)
    // "expression" in this case we return the lh expression to be equall to
    // the previous c-code generation.
    case (env, DAE.LBINARY(exp1 = lh,operator = DAE.OR(_),exp2 = rh), impl, msg)
      algorithm
        v as Values.BOOL(_) := ceval(env, lh, impl,msg,numIter);
        failure(ceval(env, rh, impl, msg, numIter));
      then
        v;

    // NOT
    case (env, DAE.LUNARY(operator = DAE.NOT(_),exp = e), impl, msg)
      algorithm
        Values.BOOL(b) := ceval(env, e, impl, msg,numIter+1);
        b_1 := boolNot(b);
      then
        Values.BOOL(b_1);

    // relations <, >, <=, >=, <>
    case (env, DAE.RELATION(exp1 = lhs,operator = relop,exp2 = rhs), impl, msg)
      algorithm
        lhs_1 := ceval(env, lhs, impl,msg,numIter);
        rhs_1 := ceval(env, rhs, impl,msg,numIter);
        v := cevalRelation(lhs_1, relop, rhs_1);
      then
        v;

    case (_, DAE.RANGE(), _, _)
      then cevalRange(inEnv, inExp, inBoolean, inMsg, numIter);

    // cast integer to real
    case (env, DAE.CAST(ty = DAE.T_REAL(),exp = e), impl, msg)
      algorithm
        Values.INTEGER(i) := ceval(env, e, impl, msg,numIter+1);
        r := intReal(i);
      then
        Values.REAL(r);

    // cast real to integer
    case (env, DAE.CAST(ty = DAE.T_INTEGER(), exp = e), impl, msg)
      algorithm
        Values.REAL(r) := ceval(env, e, impl,msg,numIter+1);
        i := realInt(r);
      then
        Values.INTEGER(i);

    // cast integer to enum
    case (env, DAE.CAST(ty = DAE.T_ENUMERATION(path = path, names = n), exp = e), impl, msg)
      algorithm
        Values.INTEGER(i) := ceval(env, e, impl, msg,numIter+1);
        str := listGet(n, i);
        path := AbsynUtil.joinPaths(path, Absyn.IDENT(str));
      then
        Values.ENUM_LITERAL(path, i);

    // cast integer array to real array
    case (env, DAE.CAST(ty = DAE.T_ARRAY(ty = DAE.T_REAL()),exp = e), impl, msg)
      algorithm
        Values.ARRAY(ivals,dims) := ceval(env, e, impl, msg,numIter+1);
        rvals := ValuesUtil.typeConvert(DAE.T_INTEGER_DEFAULT, DAE.T_REAL_DEFAULT, ivals);
      then
        Values.ARRAY(rvals,dims);

    // if expressions, select then/else branch if condition is true/false
    case (env, DAE.IFEXP(expCond = cond,expThen = e1,expElse = e2), impl, msg)
      algorithm
        v := ceval(env, cond, impl, msg, numIter+1);
         // ifexp true then then branch, else else branch"
        Values.BOOL(resBool) := v;
        v := ceval(env, if resBool then e1 else e2, impl, msg,numIter);
      then
        v;

    // indexing for array[integer index]
    case (env, DAE.ASUB(exp = e,sub = ((DAE.INDEX(DAE.ICONST(indx)))::{})), impl, msg)
      algorithm
        Values.ARRAY(vals,_) := ceval(env, e, impl, msg,numIter+1) "asub" ;
        v := listGet(vals, indx);
      then
        v;

    // indexing for array[subscripts]
    case (env, DAE.ASUB(exp = e,sub = subs ), impl, msg)
      algorithm
        expl := list(Expression.getSubscriptExp(sub) for sub in subs);
        Values.ARRAY(vals,dims) := ceval(env, e, impl, msg,numIter+1);
        es_1 := cevalList(env, expl, impl, msg,numIter);
        v := listHead(es_1);
        v := ValuesUtil.nthnthArrayelt(es_1,Values.ARRAY(vals,dims),v);
      then
        v;

    // indexing for tuple[index]
    case (env, DAE.TSUB(exp = e,ix = indx), impl, msg)
      algorithm
        Values.TUPLE(vals) := ceval(env, e, impl, msg,numIter+1);
        v := listGet(vals, indx);
      then
        v;

    case (env, DAE.REDUCTION(reductionInfo=DAE.REDUCTIONINFO(iterType = iterType, path = path, foldName=foldName, resultName=resultName, foldExp = foldExp, defaultValue = ov, exprType = ty), expr = daeExp, iterators = iterators), impl, msg)
      algorithm
        (valMatrix, names, dims, tys) := cevalReductionIterators(env, iterators, impl, msg,numIter+1);
        // print("Before:\n");print(stringDelimitList(List.map1(List.mapList(valMatrix, ValuesDump.valString), stringDelimitList, ","), "\n") + "\n");
        valMatrix := makeReductionAllCombinations(valMatrix,iterType);
        // print("After:\n");print(stringDelimitList(List.map1(List.mapList(valMatrix, ValuesDump.valString), stringDelimitList, ","), "\n") + "\n");
        // print("Start cevalReduction: " + AbsynUtil.pathString(path) + " " + ExpressionBasics.printExpStr(daeExp) + "\n");
        saved := saveVariables(foldName :: resultName :: names, env);
        try
          ov := cevalReduction(env, path, ov, daeExp, ty, foldName, resultName, foldExp, names, listReverse(valMatrix), tys, impl, msg,numIter+1);
        else
          restoreVariables(saved, env);
          fail();
        end try;
        restoreVariables(saved, env);
        value := Util.getOptionOrDefault(ov, Values.META_FAIL());
        value := backpatchArrayReduction(path, iterType, value, dims);
      then value;

    case (_, DAE.EMPTY(), _, _)
      algorithm
        s := ComponentReferenceBasics.printComponentRefStr(inExp.name);
        v := Types.typeToValue(inExp.ty);
      then
        Values.EMPTY(inExp.scope, s, v, inExp.tyStr);

    case (_, _, _, _) guard Config.getGraphicsExpMode()
      algorithm
        ty := Expression.typeof(inExp);
        v := Types.typeToValue(ty);
      then Values.EMPTY("#graphicsExp#", ExpressionBasics.printExpStr(inExp), v, TypesDump.unparseType(ty));

    // ceval can fail and that is ok, caught by other rules...
    case (env, e, _, _) // Absyn.MSG())
      algorithm
        true := Flags.isSet(Flags.CEVAL);
        Debug.traceln("- Ceval.ceval failed: " + ExpressionBasics.printExpStr(e));
        Debug.traceln("  Scope: " + env.scope);
      then
        fail();
  end matchcontinue;
end cevalWork2;

protected function cevalBuiltin
"Helper for ceval. Parts for builtin calls are moved here, for readability.
  See ceval for documentation.
  NOTE:    It\'s ok if cevalBuiltin fails. Just means the call was not a builtin function"
  input Variables inEnv;
  input DAE.Exp inExp;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
  partial function HandlerFunc
    input Variables inEnvFrameLst;
    input list<DAE.Exp> inExpExpLst;
    input Boolean inBoolean;
    input Absyn.Msg inMsg;
    input Integer numIter;
    output Values.Value outValue;
  end HandlerFunc;
algorithm
  outValue:=
  matchcontinue (inEnv, inExp, inBoolean, inMsg)
    local
      Values.Value v,newval;
      Variables env;
      DAE.Exp exp,dim,e;
      Boolean impl;
      Absyn.Msg msg;
      HandlerFunc handler;
      String id;
      list<DAE.Exp> args,expl;
      list<Values.Value> vallst;
      Absyn.Path path;

    case (env, DAE.SIZE(exp = exp,sz = SOME(dim)), impl, msg)
      algorithm
        v := cevalBuiltinSize(env, exp, dim, impl, msg, numIter+1) "Handle size separately" ;
      then
        v;
    case (env, DAE.SIZE(exp = exp,sz = NONE()), impl, msg)
      algorithm
        v := cevalBuiltinSizeMatrix(env, exp, impl, msg,numIter+1);
      then
        v;
    case (env, DAE.CALL(path = path,expLst = args,attr = DAE.CALL_ATTR(builtin = true)), impl, msg)
      algorithm
        id := AbsynUtil.pathString(path);
        handler := cevalBuiltinHandler(id);
        v := handler(env, args, impl, msg, numIter+1);
      then v;
    case (env, (e as DAE.CALL(expLst = expl,attr = DAE.CALL_ATTR(builtin = true))), impl, msg)
      algorithm
        vallst := cevalList(env, expl, impl, msg, numIter);
        newval := BackendCevalInterface.cevalCallFunction(env.functions, e, vallst, impl, msg, numIter+1);
      then newval;
  end matchcontinue;
end cevalBuiltin;

protected function cevalBuiltinHandler
"This function dispatches builtin functions and operators to a dedicated
  function that evaluates that particular function.
  It takes an identifier as input and returns a function that evaluates that
  function or operator.
  NOTE: size handled specially. see cevalBuiltin:
        removed: case (\"size\") => cevalBuiltinSize"
  input Absyn.Ident inIdent;
  output HandlerFunc handler;
  partial function HandlerFunc
    input Variables inEnv;
    input list<DAE.Exp> inExpExpLst;
    input Boolean inBoolean;
    input Absyn.Msg inMsg;
    input Integer numIter;
    output Values.Value outValue;
  end HandlerFunc;
algorithm
  handler := match inIdent
    local
      String id;
    case "floor" then cevalBuiltinFloor;
    case "ceil" then cevalBuiltinCeil;
    case "abs" then cevalBuiltinAbs;
    case "sqrt" then cevalBuiltinSqrt;
    case "nthRoot" then cevalBuiltinNthRoot;
    case "div" then cevalBuiltinDiv;
    case "sin" then cevalBuiltinSin;
    case "cos" then cevalBuiltinCos;
    case "tan" then cevalBuiltinTan;
    case "sinh" then cevalBuiltinSinh;
    case "cosh" then cevalBuiltinCosh;
    case "tanh" then cevalBuiltinTanh;
    case "asin" then cevalBuiltinAsin;
    case "acos" then cevalBuiltinAcos;
    case "atan" then cevalBuiltinAtan;
    case "atan2" then cevalBuiltinAtan2;
    case "log" then cevalBuiltinLog;
    case "log10" then cevalBuiltinLog10;
    case "integer" then cevalBuiltinInteger;
    case "boolean" then cevalBuiltinBoolean;
    case "mod" then cevalBuiltinMod;
    case "max" then cevalBuiltinMax;
    case "min" then cevalBuiltinMin;
    case "rem" then cevalBuiltinRem;
    case "sum" then cevalBuiltinSum;
    case "diagonal" then cevalBuiltinDiagonal;
    case "sign" then cevalBuiltinSign;
    case "exp" then cevalBuiltinExp;
    case "noEvent" then cevalBuiltinNoevent;
    case "cat" then cevalBuiltinCat;
    case "identity" then cevalBuiltinIdentity;
    case "promote" then cevalBuiltinPromote;
    case "String" then cevalBuiltinString;
    case "Integer" then cevalBuiltinIntegerEnumeration;
    case "rooted" then cevalBuiltinRooted; //
    case "cross" then cevalBuiltinCross;
    case "fill" then cevalBuiltinFill;
    case "Modelica.Utilities.Strings.substring" then cevalBuiltinSubstring;
    case "print" then cevalBuiltinPrint;
    case "fail" then cevalBuiltinFail;
    // BTH
    /*
    case "Clock"
      algorithm
        true = Config.synchronousFeaturesAllowed();
      then cevalBuiltinClock; */
    // MetaModelica type conversions
    case "numBits" then cevalNumBits;
    case "integerMax" then cevalIntegerMax;

    //case "semiLinear" then cevalBuiltinSemiLinear;
    //case "delay" then cevalBuiltinDelay;
    case id
      algorithm
        true := Flags.isSet(Flags.CEVAL);
        Debug.traceln("No cevalBuiltinHandler found for " + id);
      then
        fail();
  end match;
end cevalBuiltinHandler;




public function cevalKnownExternalFuncs "Evaluates external functions that are known, e.g. all math functions."
  input AvlTreePathFunction.Tree functions;
  input Absyn.Path funcpath;
  input list<Values.Value> vals;
  input Absyn.Msg msg;
  output Values.Value res;
protected
  String id;
algorithm
  DAE.FUNCTION(functions = DAE.FUNCTION_EXT(externalDecl = DAE.EXTERNALDECL(name = id)) :: _) :=
    Util.getOption(AvlTreePathFunction.get(functions, funcpath));
  isKnownExternalFunc(id);
  res := cevalKnownExternalFuncs2(id, vals, msg);
end cevalKnownExternalFuncs;

public function isKnownExternalFunc "\"known\", i.e. no compilation required."
  input String id;
algorithm
  ():=  match id
    case "acos" then ();
    case "asin" then ();
    case "atan" then ();
    case "atan2" then ();
    case "cos" then ();
    case "cosh" then ();
    case "exp" then ();
    case "log" then ();
    case "log10" then ();
    case "sin" then ();
    case "sinh" then ();
    case "tan" then ();
    case "tanh" then ();
    case "print" then ();
    case "ModelicaStreams_closeFile" then ();
    case "ModelicaStrings_substring" then ();
    case "ModelicaStrings_length" then ();
    case "ModelicaInternal_print" then ();
    case "ModelicaInternal_countLines" then ();
    case "ModelicaInternal_readLine" then ();
    case "ModelicaInternal_stat" then ();
    case "ModelicaInternal_fullPathName" then ();
    case "ModelicaStrings_compare" then ();
    case "ModelicaStrings_scanReal" then ();
    case "ModelicaStrings_skipWhiteSpace" then ();
    case "ModelicaError" then ();
    case "OpenModelica_regex" then ();
  end match;
end isKnownExternalFunc;

protected function cevalKnownExternalFuncs2 "Helper function to cevalKnownExternalFuncs, does the evaluation."
  input String id;
  input list<Values.Value> inValuesValueLst;
  input Absyn.Msg inMsg;
  output Values.Value outValue;
algorithm
  outValue := match (id, inValuesValueLst)
    local
      Real rv_1,rv,rv1,rv2;
      String str,re;
      Integer start, stop, i, n;
      Boolean extended, insensitive;
      list<String> strs;
      list<Values.Value> vals;
      Values.Value v;

    case ("acos", {Values.REAL(real = rv)})
      algorithm
        true := rv >= -1.0 and rv <= 1.0;
        rv_1 := acos(rv);
      then
        Values.REAL(rv_1);
    case ("asin", {Values.REAL(real = rv)})
      algorithm
        true := rv >= -1.0 and rv <= 1.0;
        rv_1 := asin(rv);
      then
        Values.REAL(rv_1);
    case ("atan", {Values.REAL(real = rv)})
      algorithm
        rv_1 := atan(rv);
      then
        Values.REAL(rv_1);
    case ("atan2", {Values.REAL(real = rv1),Values.REAL(real = rv2)})
      algorithm
        rv_1 := atan2(rv1, rv2);
      then
        Values.REAL(rv_1);
    case ("cos", {Values.REAL(real = rv)})
      algorithm
        rv_1 := cos(rv);
      then
        Values.REAL(rv_1);
    case ("cosh", {Values.REAL(real = rv)})
      algorithm
        rv_1 := cosh(rv);
      then
        Values.REAL(rv_1);
    case ("exp", {Values.REAL(real = rv)})
      algorithm
        rv_1 := exp(rv);
      then
        Values.REAL(rv_1);
    case ("log", {Values.REAL(real = rv)})
      algorithm
        true := rv > 0;
        rv_1 := log(rv);
      then
        Values.REAL(rv_1);
    case ("log10", {Values.REAL(real = rv)})
      algorithm
        true := rv > 0;
        rv_1 := log10(rv);
      then
        Values.REAL(rv_1);
    case ("sin", {Values.REAL(real = rv)})
      algorithm
        rv_1 := sin(rv);
      then
        Values.REAL(rv_1);
    case ("sinh", {Values.REAL(real = rv)})
      algorithm
        rv_1 := sinh(rv);
      then
        Values.REAL(rv_1);
    case ("tan", {Values.REAL(real = rv)})
      algorithm
        rv_1 := tan(rv);
      then
        Values.REAL(rv_1);
    case ("tanh", {Values.REAL(real = rv)})
      algorithm
        rv_1 := tanh(rv);
      then
        Values.REAL(rv_1);

    case ("ModelicaStrings_substring", {
           Values.STRING(string = str),
           Values.INTEGER(integer = start),
           Values.INTEGER(integer = stop)
          })
      algorithm
        str := substring(str, start, stop);
      then
        Values.STRING(str);
    case ("ModelicaStrings_length", {Values.STRING(str)})
      algorithm
        i := stringLength(str);
      then Values.INTEGER(i);
    case ("print", {Values.STRING(str)})
      algorithm
        print(str);
      then Values.NORETCALL();

    case ("OpenModelica_regex", {Values.STRING(str),Values.STRING(re),Values.INTEGER(i),Values.BOOL(extended),Values.BOOL(insensitive)})
      algorithm
        (n,strs) := System.regex(str,re,i,extended,insensitive);
        vals := List.map(strs,ValuesMake.makeString);
        v := Values.ARRAY(vals,{i});
      then Values.TUPLE({Values.INTEGER(n),v});

  end match;
end cevalKnownExternalFuncs2;

protected constant Absyn.Path EnumCompareLess = Absyn.QUALIFIED("Modelica",Absyn.QUALIFIED("Utilities",Absyn.QUALIFIED("Types",Absyn.QUALIFIED("Compare",Absyn.IDENT("Less")))));
protected constant Absyn.Path EnumCompareEqual = Absyn.QUALIFIED("Modelica",Absyn.QUALIFIED("Utilities",Absyn.QUALIFIED("Types",Absyn.QUALIFIED("Compare",Absyn.IDENT("Equal")))));
protected constant Absyn.Path EnumCompareGreater = Absyn.QUALIFIED("Modelica",Absyn.QUALIFIED("Utilities",Absyn.QUALIFIED("Types",Absyn.QUALIFIED("Compare",Absyn.IDENT("Greater")))));

protected function cevalMatrixElt "Evaluates the expression of a matrix constructor, e.g. {1,2;3,4}"
  input Variables inEnv;
  input list<list<DAE.Exp>> inMatrix "matrix constr. elts";
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter;
  output list<Values.Value> outValues = {};
protected
  Values.Value v;
  list<Values.Value> vl;
algorithm
  for expl in inMatrix loop
    vl := cevalList(inEnv,expl,inBoolean,inMsg,numIter);
    v := ValuesMake.makeArray(vl);
    outValues := v::outValues;
  end for;
  outValues := listReverseInPlace(outValues);
end cevalMatrixElt;

protected function cevalBuiltinSize "Evaluates the size operator."
  input Variables inEnv1;
  input DAE.Exp inExp2;
  input DAE.Exp inDimExp;
  input Boolean inBoolean4;
  input Absyn.Msg inMsg6;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inEnv1, inExp2, inDimExp, inBoolean4, inMsg6)
    local
      DAE.Type tp;
      list<Integer> sizelst,adims;
      Integer dim,dim_1,dimv,len,i;
      Variables env;
      DAE.ComponentRef cr;
      Boolean impl,bl;
      Absyn.Msg msg;
      Values.Value v2,val;
      DAE.Exp exp,e,dimExp;
      String expstr;
      list<DAE.Exp> es;
      list<list<DAE.Exp>> mat;

    case (_, DAE.MATRIX(matrix=mat), DAE.ICONST(1), _, _)
      algorithm
        i := listLength(mat);
      then
        Values.INTEGER(i);

    case (_, DAE.MATRIX(matrix=mat), DAE.ICONST(2), _, _)
      algorithm
        i := listLength(listHead(mat));
      then
        Values.INTEGER(i);

    case (env, DAE.MATRIX(matrix=mat), DAE.ICONST(dim), impl, msg)
      algorithm
        bl := (dim>2);
        true := bl;
        dim_1 := dim-2;
        e := listHead(listHead(mat));
        Values.INTEGER(i) := cevalBuiltinSize(env,e,DAE.ICONST(dim_1),impl,msg,numIter+1);
      then
        Values.INTEGER(i);

    case (env, DAE.CREF(componentRef = cr as DAE.CREF_IDENT(subscriptLst = {})), dimExp, impl, msg)
      algorithm
        VARIABLE(ty = tp) := lookupVariable(cr.ident, env);
        true := Types.dimensionsKnown(tp);
        sizelst as (_ :: _) := Types.getDimensionSizes(tp);
        Values.INTEGER(dim) := ceval(env, dimExp, impl, msg,numIter+1);
        i := listGet(sizelst, dim);
      then
        Values.INTEGER(i);

    // For crefs with a value, e.g. size(x,1) when Real x[:]=fill(0,1);
    case (env, (DAE.CREF(componentRef = cr)), dimExp, impl, msg)
      algorithm
        VARIABLE(value = SOME(val)) := lookupVariable(ComponentReferenceBasics.crefFirstIdent(cr), env);
        Values.INTEGER(dimv) := ceval(env,dimExp,impl,msg,numIter+1);
        val := cevalCrefValue(env, cr, val, impl, msg, numIter+1);
        v2 := cevalBuiltinSize2(val, dimv);
      then
        v2;

    case (env, DAE.ARRAY(array = (exp :: es)), dimExp, impl, msg)
      algorithm
        // Special case for array expressions with nonconstant values.
        // For now: only arrays of scalar elements.
        // TODO generalize to arbitrary dimensions
        Values.INTEGER(1) := ceval(env, dimExp, impl, msg, numIter+1);
        len := listLength(exp :: es);
      then
        Values.INTEGER(len);

    // For expressions with value binding that can not determine type
    // e.g. size(x,2) when Real x[:,:]=fill(0.0,0,2); empty array with second dimension == 2, no way of
    // knowing that from the value. Must investigate the expression itself.
    case (env, exp, dimExp, impl, msg)
      algorithm
        val := ceval(env,exp,impl,msg,numIter+1);
        Values.INTEGER(dimv) := ceval(env,dimExp,impl,msg,numIter+1);
        v2 := match val
               case Values.ARRAY({},adims) then Values.INTEGER(listGet(adims,dimv));
               else cevalBuiltinSize2(val, dimv);
             end match;
      then
        v2;

    case (_, exp, _, _, Absyn.MSG())
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Print.printErrorBuf("#-- Ceval.cevalBuiltinSize failed: ");
        expstr := ExpressionBasics.printExpStr(exp);
        Print.printErrorBuf(expstr);
        Print.printErrorBuf("\n");
      then
        fail();

  end matchcontinue;
end cevalBuiltinSize;

protected function cevalBuiltinSize2 "Helper function to cevalBuiltinSize"
  input Values.Value inValue;
  input Integer inInteger;
  output Values.Value outValue;
algorithm
  outValue := matchcontinue (inValue,inInteger)
    local
      Integer dim,ind_1,ind;
      list<Values.Value> lst;
      Values.Value l;
      Values.Value dimVal;

    case (Values.ARRAY(valueLst = lst),1)
      algorithm
        dim := listLength(lst);
      then
        Values.INTEGER(dim);

    case (Values.ARRAY(valueLst = (l :: _)),ind)
      algorithm
        ind_1 := ind - 1;
        dimVal := cevalBuiltinSize2(l, ind_1);
      then
        dimVal;

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Ceval.cevalBuiltinSize2 failed\n");
      then
        fail();
  end matchcontinue;
end cevalBuiltinSize2;

protected function cevalBuiltinAbs "author: LP
  Evaluates the abs operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
      Integer iv;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env,exp,impl,msg,numIter+1);
        rv_1 := realAbs(rv);
      then
        Values.REAL(rv_1);
    case (env, {exp}, impl, msg)
      algorithm
        Values.INTEGER(iv) := ceval(env,exp,impl,msg,numIter+1);
        iv := intAbs(iv);
      then
        Values.INTEGER(iv);
  end matchcontinue;
end cevalBuiltinAbs;

protected function cevalBuiltinSign "author: PA
  Evaluates the sign operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv;
      Boolean b1,b2,b3,impl;
      Variables env;
      DAE.Exp exp;
      Absyn.Msg msg;
      Integer iv,iv_1;
      Values.Value v;

    case (env, {exp}, impl, msg)
      algorithm
        v := ceval(env,exp,impl,msg,numIter+1);
        (b1, b2, b3) := match v
          case Values.REAL(rv) then ((rv > 0.0), (rv < 0.0), (rv == 0.0));
          case Values.INTEGER(iv) then ((iv > 0), (iv < 0), (iv == 0));
        end match;
        {(_,iv_1)} := List.select({(b1,1),(b2,-1),(b3,0)}, Util.tuple21);
      then
        Values.INTEGER(iv_1);

  end match;
end cevalBuiltinSign;

protected function cevalBuiltinExp "author: PA
  Evaluates the exp function"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env,exp,impl,msg,numIter+1);
        rv_1 := .exp(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinExp;

protected function cevalBuiltinNoevent "author: PA
  Evaluates the noEvent operator. During constant evaluation events are not
  considered, so evaluation will simply remove the operator and evaluate the
  operand."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Values.Value v;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        v := ceval(env,exp,impl,msg,numIter+1);
      then
        v;
  end match;
end cevalBuiltinNoevent;

protected function cevalBuiltinCat "author: PA
  Evaluates the cat operator, for matrix concatenation."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Integer dim_int;
      list<Values.Value> mat_lst;
      Values.Value v;
      Variables env;
      DAE.Exp dim;
      list<DAE.Exp> matrices;
      Boolean impl;
      Absyn.Msg msg;

    case (env, (dim :: matrices), impl, msg)
      algorithm
        Values.INTEGER(dim_int) := ceval(env,dim,impl,msg,numIter+1);
        mat_lst := cevalList(env, matrices, impl, msg,numIter);
        v := cevalCat(mat_lst, dim_int);
      then
        v;

  end match;
end cevalBuiltinCat;

protected function cevalBuiltinIdentity "author: PA
  Evaluates the identity operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Integer dimension;
      Variables env;
      DAE.Exp dim;
      Boolean impl;
      Absyn.Msg msg;
      Values.Value res;

    case (env, {dim}, impl, msg)
      algorithm
        Values.INTEGER(dimension) := ceval(env,dim,impl,msg,numIter+1);
        res := Values.ARRAY(list(Values.ARRAY(list(if i==j then Values.INTEGER(1) else Values.INTEGER(0) for i in 1:dimension),{dimension}) for j in 1:dimension), {dimension,dimension});
      then
        res;

  end match;
end cevalBuiltinIdentity;

protected function cevalBuiltinPromote "author: PA
  Evaluates the internal promote operator, for promotion of arrays"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Values.Value arr_val,res;
      Integer dim_val;
      Variables env;
      DAE.Exp arr,dim;
      Boolean impl;
      Absyn.Msg msg;
      list<Integer> dims;

    case (env, {arr,dim}, impl, msg)
      algorithm
        arr_val as Values.ARRAY(dimLst=dims) := ceval(env, arr, impl, msg,numIter+1);
        Values.INTEGER(dim_val) := ceval(env, dim, impl, msg,numIter+1);
        res := cevalBuiltinPromote2(arr_val, dim_val - listLength(dims));
      then
        res;
  end match;
end cevalBuiltinPromote;

protected function cevalBuiltinPromote2 "Helper function to cevalBuiltinPromote"
  input Values.Value inValue;
  input Integer inInteger;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inValue,inInteger)
    local
      Values.Value v;
      Integer n_1,n,i;
      list<Values.Value> vs_1,vs;
      list<Integer> il;
    case (v,0) then Values.ARRAY({v},{1});
    case (Values.ARRAY(valueLst = vs, dimLst = i::_),n)
      algorithm
        n_1 := n - 1;
        if listEmpty(vs) then
          vs_1 := vs;
          il := listRest(inValue.dimLst);
          il := listAppend(List.fill(0, n-listLength(il)), il);
        else
          vs_1 as (Values.ARRAY(dimLst = il)::_) := List.map1(vs, cevalBuiltinPromote2, n_1);
        end if;
      then Values.ARRAY(vs_1,i::il);
    case (v,n)
      algorithm
        failure(Values.ARRAY() := v);
        n_1 := n - 1;
        v as Values.ARRAY(dimLst = il) := cevalBuiltinPromote2(v, n_1);
      then Values.ARRAY({v},1::il);
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Ceval.cevalBuiltinPromote2 failed\n");
      then fail();
  end matchcontinue;
end cevalBuiltinPromote2;

protected function cevalBuiltinSubstring "
  author: PA
  Evaluates the String operator String(r), String(i), String(b), String(e).
  TODO: Also evaluate String(r, significantDigits=d), and String(r, format=s)."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Variables env;
      DAE.Exp str_exp, start_exp, stop_exp;
      Boolean impl;
      Absyn.Msg msg;
      String str;
      Integer start, stop;

    case (env, {str_exp, start_exp, stop_exp}, impl, msg)
      algorithm
        Values.STRING(str) := ceval(env, str_exp, impl, msg,numIter+1);
        Values.INTEGER(start) := ceval(env, start_exp, impl, msg,numIter+1);
        Values.INTEGER(stop) := ceval(env, stop_exp, impl, msg,numIter+1);
        str := substring(str, start, stop);
      then
        Values.STRING(str);
  end match;
end cevalBuiltinSubstring;

protected function cevalBuiltinString "
  author: PA
  Evaluates the String operator String(r), String(i), String(b), String(e).
  TODO: Also evaluate String(r, significantDigits=d), and String(r, format=s)."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Variables env;
      DAE.Exp exp, len_exp, justified_exp, sig_dig;
      Boolean impl;
      Absyn.Msg msg;
      String str,format;
      Integer i,len,sig; Real r; Boolean b, left_just;
      Absyn.Path p;
      Values.Value v;

    case (env, {exp, len_exp, justified_exp}, impl, msg)
      algorithm
        v := ceval(env, exp, impl, msg, numIter+1);
        str := match v
          case Values.INTEGER(i) then intString(i);
          case Values.BOOL(b) then boolString(b);
          case Values.ENUM_LITERAL(name = p) then AbsynUtil.pathLastIdent(p);
        end match;
        str := cevalBuiltinStringFormat(env, str, len_exp, justified_exp, impl, msg, numIter+1);
      then
        Values.STRING(str);

    case (env, {exp, sig_dig, len_exp, justified_exp}, impl, msg)
      algorithm
        Values.REAL(r) := ceval(env, exp, impl, msg,numIter+1);
        Values.INTEGER(len) := ceval(env, len_exp, impl, msg,numIter+1);
        Values.BOOL(left_just) := ceval(env, justified_exp, impl, msg,numIter+1);
        Values.INTEGER(sig) := ceval(env, sig_dig, impl, msg,numIter+1);
        format := "%" + (if left_just then "-" else "") + intString(len) + "." + intString(sig) + "g";
        // %.{sig}g is at most sig + 7 characters long; a negative precision means 6.
        str := System.snprintff(format, max(len, max(sig, 6) + 7), r);
      then
        Values.STRING(str);

  end match;
end cevalBuiltinString;

protected function cevalBuiltinStringFormat
  "This function formats a string by using the minimumLength and leftJustified
  arguments to the String function."
  input Variables inEnv;
  input String inString;
  input DAE.Exp lengthExp;
  input DAE.Exp justifiedExp;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output String outString;
protected
  Integer min_length;
  Boolean left_justified;
algorithm
  Values.INTEGER(integer = min_length) :=
    ceval(inEnv, lengthExp, inBoolean, inMsg,numIter+1);
  Values.BOOL(boolean = left_justified) :=
    ceval(inEnv, justifiedExp, inBoolean, inMsg,numIter+1);
  outString := ExpressionSimplify.cevalBuiltinStringFormat(inString, stringLength(inString), min_length, left_justified);
end cevalBuiltinStringFormat;

protected function cevalBuiltinPrint
  "Prints a String to stdout"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
      String str;
    case (env, {exp}, impl, msg)
      algorithm
        Values.STRING(str) := ceval(env, exp, impl, msg,numIter+1);
        print(str);
      then
        Values.NORETCALL();
  end match;
end cevalBuiltinPrint;

protected function cevalNumBits
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue := match inExpExpLst
    local
      Integer i;
    case {}
      algorithm
         i := System.numBits();
      then
        Values.INTEGER(i);
  end match;
end cevalNumBits;

protected function cevalIntegerMax
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue := match inExpExpLst
    local
      Integer i;
    case {}
      algorithm
         i := System.intMaxLit();
      then
        Values.INTEGER(i);
  end match;
end cevalIntegerMax;

protected function cevalCat "evaluates the cat operator given a list of
  array values and a concatenation dimension."
  input list<Values.Value> v_lst;
  input Integer dim;
  output Values.Value outValue;
protected
  list<Values.Value> v_lst_1;
algorithm
  v_lst_1 := catDimension(v_lst, dim);
  outValue := ValuesMake.makeArray(v_lst_1);
end cevalCat;

protected function catDimension "Helper function to cevalCat, concatenates a list
  arrays as Values, given a dimension as integer."
  input list<Values.Value> inValuesValueLst;
  input Integer inInteger;
  output list<Values.Value> outValuesValueLst;
algorithm
  outValuesValueLst:=
  matchcontinue (inValuesValueLst,inInteger)
    local
      list<list<Values.Value>> vlst_lst,v_lst_lst,v_lst_lst_1;
      list<Values.Value> v_lst_1,vlst;
      Integer dim_1,dim,i1,i2;
      list<Integer> il;
    case (vlst,1) /* base case for first dimension */
      algorithm
        vlst_lst := List.map(vlst, ValuesUtil.arrayValues);
        v_lst_1 := List.flatten(vlst_lst);
      then
        v_lst_1;
    case (vlst,dim)
      algorithm
        v_lst_lst := List.map(vlst, ValuesUtil.arrayValues);
        dim_1 := dim - 1;
        v_lst_lst_1 := catDimension2(v_lst_lst, dim_1);
        v_lst_1 := List.map(v_lst_lst_1, ValuesMake.makeArray);
        Values.ARRAY(dimLst = i2::il) :: _ := v_lst_1;
        i1 := listLength(v_lst_1);
        v_lst_1 := cevalBuiltinTranspose2(v_lst_1, 1, i2::i1::il);
      then
        v_lst_1;
  end matchcontinue;
end catDimension;

protected function catDimension2 "author: PA
  Helper function to catDimension."
  input list<list<Values.Value>> inValuesValueLstLst;
  input Integer inInteger;
  output list<list<Values.Value>> outValuesValueLstLst;
algorithm
  outValuesValueLstLst:=
  matchcontinue (inValuesValueLstLst,inInteger)
    local
      list<Values.Value> l_lst,first_lst,first_lst_1;
      list<list<Values.Value>> first_lst_2,lst,rest,rest_1,res;
      Integer dim;
    case (lst,dim)
      algorithm
        l_lst := listHead(lst);
        1 := listLength(l_lst);
        first_lst := List.map(lst, listHead);
        first_lst_1 := catDimension(first_lst, dim);
        first_lst_2 := List.map(first_lst_1, List.create);
      then
        first_lst_2;
    case (lst,dim)
      algorithm
        first_lst := List.map(lst, listHead);
        rest := List.map(lst, listRest);
        first_lst_1 := catDimension(first_lst, dim);
        rest_1 := catDimension2(rest, dim);
        res := List.threadMap(rest_1, first_lst_1, List.consr);
      then
        res;
  end matchcontinue;
end catDimension2;

protected function cevalBuiltinFloor "author: LP
  evaluates the floor operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        rv_1 := floor(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinFloor;

protected function cevalBuiltinCeil "author: LP
  evaluates the ceil operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match(inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1,rvt,realRet;
      Integer ri,ri_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
      Values.Value v;

    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl, msg, numIter+1);

        rv_1 := floor(rv);
        ri := realInt(rv_1);
        rvt := intReal(ri);
        ri_1 := ri + 1;
        realRet := intReal(ri_1);

        v := if (rvt == rv) then Values.REAL(rvt) else Values.REAL(realRet);
      then
        v;

  end match;
end cevalBuiltinCeil;

protected function cevalBuiltinSqrt "author: LP
  Evaluates the builtin sqrt operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match(inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
      SourceInfo info;

    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        if (rv < 0.0)
        then
          Absyn.MSG(info = info) := msg;
          Error.addSourceMessage(Error.NEGATIVE_SQRT, {}, info);
          fail();
        else
          rv_1 := sqrt(rv);
        end if;
      then
        Values.REAL(rv_1);

  end match;
end cevalBuiltinSqrt;

protected function cevalBuiltinNthRoot
  "Evaluates the builtin nthRoot operator."
  input Variables env;
  input list<DAE.Exp> args;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
        output Values.Value outValue;
protected
  DAE.Exp v_exp, n_exp;
  Real v;
  Integer n;
  SourceInfo info;
algorithm
  {v_exp, n_exp} := args;
  Values.REAL(v)    := ceval(env, v_exp, impl, msg, numIter + 1);
  Values.INTEGER(n) := ceval(env, n_exp, impl, msg, numIter + 1);

  if n <= 0 then
    Absyn.MSG(info = info) := msg;
    Error.addSourceMessage(Error.NON_POSITIVE_NTH_ROOT, {String(v), String(n)}, info);
    fail();
  end if;

  if intMod(n, 2) == 0 and v < 0 then
    Absyn.MSG(info = info) := msg;
    Error.addSourceMessage(Error.NEGATIVE_NTH_ROOT, {String(v), String(n)}, info);
    fail();
  end if;

  outValue := Values.REAL(v ^ (1/n));
end cevalBuiltinNthRoot;

protected function cevalBuiltinSin "author: LP
  Evaluates the builtin sin function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl, msg, numIter+1);
        rv_1 := sin(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinSin;

protected function cevalBuiltinSinh "author: PA
  Evaluates the builtin sinh function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        rv_1 := sinh(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinSinh;

protected function cevalBuiltinCos "author: LP
  Evaluates the builtin cos function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        rv_1 := cos(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinCos;

protected function cevalBuiltinCosh "author: PA
  Evaluates the builtin cosh function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        rv_1 := cosh(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinCosh;

protected function cevalBuiltinLog "author: LP
  Evaluates the builtin Log function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl, msg,numIter+1);
        true := rv > 0; // TODO: Print error-message?
        rv_1 := log(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinLog;

protected function cevalBuiltinLog10
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        true := rv > 0; // TODO: Print error-message?
        rv_1 := log10(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinLog10;

protected function cevalBuiltinTan "author: LP
  Evaluates the builtin tan function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv,inExpExpLst)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
    case (env,{exp})
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl, msg,numIter+1);
        rv_1 := tan(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinTan;

protected function cevalBuiltinTanh "author: PA
  Evaluates the builtin tanh function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
         rv_1 := tanh(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinTanh;

protected function cevalBuiltinAsin "author: PA
  Evaluates the builtin asin function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        true := rv >= -1.0 and rv <= 1.0;
        rv_1 := asin(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinAsin;

protected function cevalBuiltinAcos "author: PA
  Evaluates the builtin acos function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        true := rv >= -1.0 and rv <= 1.0;
        rv_1 := acos(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinAcos;

protected function cevalBuiltinAtan "author: PA
  Evaluates the builtin atan function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg) /* atan is not implemented in MetaModelica Compiler (MMC) for some strange reason. */
      algorithm
        Values.REAL(rv) := ceval(env, exp, impl,msg,numIter+1);
        rv_1 := atan(rv);
      then
        Values.REAL(rv_1);
  end match;
end cevalBuiltinAtan;

protected function cevalBuiltinAtan2
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv,rv_1,rv_2;
      Variables env;
      DAE.Exp exp1,exp2;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.REAL(rv_1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.REAL(rv_2) := ceval(env, exp2, impl, msg,numIter+1);
        rv := atan2(rv_1,rv_2);
      then
        Values.REAL(rv);
  end match;
end cevalBuiltinAtan2;

protected function cevalBuiltinDiv "author: LP
  Evaluates the builtin div operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv1,rv2,rv_1,rv_2;
      Integer ri,ri_1,ri1,ri2;
      Variables env;
      DAE.Exp exp1,exp2;
      Boolean impl;
      Absyn.Msg msg;
      String exp1_str,exp2_str,lh_str,rh_str;
      Boolean b;
      SourceInfo info;

    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.REAL(rv1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.REAL(rv2) := ceval(env, exp2, impl, msg,numIter+1);
        rv_1 := rv1 / rv2;
        b := rv_1 < 0.0;
        rv_2 := if b then ceil(rv_1) else floor(rv_1);
      then
        Values.REAL(rv_2);
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.INTEGER(ri) := ceval(env, exp1, impl, msg,numIter+1);
        rv1 := intReal(ri);
        Values.REAL(rv2) := ceval(env, exp2, impl, msg,numIter+1);
        Error.addInternalError("cevalBuiltinDiv got Integer and Real (type error)\n", sourceInfo());
        rv_1 := rv1 / rv2;
         b := rv_1 < 0.0;
        rv_2 := if b then ceil(rv_1) else floor(rv_1);
      then
        Values.REAL(rv_2);
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.REAL(rv1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.INTEGER(ri) := ceval(env, exp2, impl, msg,numIter+1);
        Error.addInternalError("cevalBuiltinDiv got Real and Integer (type error)\n", sourceInfo());
        rv2 := intReal(ri);
        rv_1 := rv1 / rv2;
        b := rv_1 < 0.0;
        rv_2 := if b then ceil(rv_1) else floor(rv_1);
      then
        Values.REAL(rv_2);
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.INTEGER(ri1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.INTEGER(ri2) := ceval(env, exp2, impl, msg,numIter+1);
        ri_1 := intDiv(ri1,ri2);
      then
        Values.INTEGER(ri_1);
    case (env, {exp1,exp2}, impl, Absyn.MSG(info = info))
      algorithm
        Values.REAL(rv2) := ceval(env, exp2, impl, inMsg,numIter+1);
        true := (rv2 == 0.0);
        exp1_str := ExpressionBasics.printExpStr(exp1);
        exp2_str := ExpressionBasics.printExpStr(exp2);
        Error.addSourceMessage(Error.DIVISION_BY_ZERO, {exp1_str,exp2_str}, info);
      then
        fail();
    case (env, {_,exp2}, impl, Absyn.NO_MSG())
      algorithm
        Values.REAL(rv2) := ceval(env, exp2, impl, Absyn.NO_MSG(),numIter+1);
        true := (rv2 == 0.0);
      then
        fail();
    case (env, {exp1,exp2}, impl, Absyn.MSG(info = info))
      algorithm
        Values.INTEGER(ri2) := ceval(env, exp2, impl,  inMsg,numIter+1);
        true := (ri2 == 0);
        lh_str := ExpressionBasics.printExpStr(exp1);
        rh_str := ExpressionBasics.printExpStr(exp2);
        Error.addSourceMessage(Error.DIVISION_BY_ZERO, {lh_str,rh_str}, info);
      then
        fail();
    case (env, {_,exp2}, impl, Absyn.NO_MSG())
      algorithm
        Values.INTEGER(ri2) := ceval(env, exp2, impl, Absyn.NO_MSG(),numIter+1);
        true := (ri2 == 0);
      then
        fail();
  end matchcontinue;
end cevalBuiltinDiv;

protected function cevalBuiltinMod "author: LP
  Evaluates the builtin mod operator."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Values.Value outValue;
protected
  Values.Value v1, v2;
  DAE.Exp exp1,exp2;
algorithm
  {exp1,exp2} := inExpExpLst;
  v1 := ceval(inEnv, exp1, impl, msg,numIter+1);
  v2 := ceval(inEnv, exp2, impl, msg,numIter+1);
  outValue := match (v1,v2,msg)
    local
      Real rv1,rv2;
      Integer ri,ri1,ri2;
      String lhs_str,rhs_str;
      SourceInfo info;

    case (Values.REAL(rv1),Values.REAL(rv2),_)
      then (Values.REAL(mod(rv1,rv2)));
    case (Values.INTEGER(ri),Values.REAL(rv2),_)
      then (Values.REAL(mod(ri,rv2)));
    case (Values.REAL(rv1),Values.INTEGER(ri),_)
      then (Values.REAL(mod(rv1,ri)));
    case (Values.INTEGER(ri1),Values.INTEGER(ri2),_)
      then (Values.INTEGER(mod(ri1,ri2)));
    case (_,Values.REAL(rv2),Absyn.MSG(info = info))
      guard rv2 == 0.0
      algorithm
        lhs_str := ExpressionBasics.printExpStr(exp1);
        rhs_str := ExpressionBasics.printExpStr(exp2);
        Error.addSourceMessage(Error.MODULO_BY_ZERO, {lhs_str,rhs_str}, info);
      then fail();
    case (_,Values.INTEGER(0),Absyn.MSG(info = info))
      algorithm
        lhs_str := ExpressionBasics.printExpStr(exp1);
        rhs_str := ExpressionBasics.printExpStr(exp2);
        Error.addSourceMessage(Error.MODULO_BY_ZERO, {lhs_str,rhs_str}, info);
      then
        fail();
  end match;
end cevalBuiltinMod;

protected function cevalBuiltinSum "Evaluates the builtin sum function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Values.Value v;
      list<Values.Value> vals;
      Variables env;
      DAE.Exp arr;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {arr}, impl, msg)
      algorithm
        Values.ARRAY(valueLst = vals) := ceval(env, arr, impl, msg, numIter+1);
        if Types.isInteger(Expression.typeof(Expression.unboxExp(arr))) then
          if listEmpty(vals) then
            v := Values.INTEGER(0);
          else
            v as Values.INTEGER() := ValuesUtil.sumArrayelt(vals);
          end if;
        else
          if listEmpty(vals) then
            v := Values.REAL(0.0);
          else
            v as Values.REAL() := ValuesUtil.sumArrayelt(vals);
          end if;
        end if;
      then v;
  end match;
end cevalBuiltinSum;

protected function cevalBuiltinMax "author: LP
  Evaluates the builtin max function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Values.Value v,v1,v2,v_1;
      Variables env;
      DAE.Exp arr,s1,s2;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {arr}, impl, msg)
      algorithm
        v := ceval(env, arr, impl, msg,numIter+1);
        v_1 := cevalBuiltinMaxArr(v);
      then
        v_1;
    case (env, {s1,s2}, impl, msg)
      algorithm
        v1 := ceval(env, s1, impl, msg,numIter+1);
        v2 := ceval(env, s2, impl, msg,numIter+1);
        v := cevalBuiltinMax2(v1,v2);
      then
        v;
  end match;
end cevalBuiltinMax;

protected function cevalBuiltinMax2
  input Values.Value v1;
  input Values.Value v2;
  output Values.Value outValue;
algorithm
  outValue := match (v1,v2)
    local
      Integer i1, i2;
      Real r1, r2;
      Boolean b1, b2;
      String s1, s2;

    case (Values.INTEGER(i1), Values.INTEGER(i2)) then Values.INTEGER(max(i1, i2));
    case (Values.REAL(r1), Values.REAL(r2)) then Values.REAL(max(r1, r2));
    case (Values.BOOL(b1), Values.BOOL(b2)) then Values.BOOL(b1 or b2);
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL())
      then if v1.index > v2.index then v1 else v2;
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        s1 := ValuesDump.valString(v1);
        s2 := ValuesDump.valString(v2);
        Debug.traceln("- Ceval.cevalBuiltinMin2 failed: min(" + s1 + ", " + s2 + ")");
      then
        fail();
  end match;
end cevalBuiltinMax2;

protected function cevalBuiltinMaxArr "Helper function to cevalBuiltinMax."
  input Values.Value inValue;
  output Values.Value outValue;
protected
  list<Values.Value> vals;
algorithm
  Values.ARRAY(valueLst = vals) := inValue;
  outValue := cevalBuiltinMax2(v for v in vals);
end cevalBuiltinMaxArr;

protected function cevalBuiltinMin "author: PA
  Constant evaluation of builtin min function."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Values.Value v,v1,v2,v_1;
      Variables env;
      DAE.Exp arr,s1,s2;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {arr}, impl, msg)
      algorithm
        v := ceval(env, arr, impl, msg,numIter+1);
        v_1 := cevalBuiltinMinArr(v);
      then
        v_1;
    case (env, {s1,s2}, impl, msg)
      algorithm
        v1 := ceval(env, s1, impl, msg,numIter+1);
        v2 := ceval(env, s2, impl, msg,numIter+1);
        v := cevalBuiltinMin2(v1, v2);
      then
        v;
  end match;
end cevalBuiltinMin;

protected function cevalBuiltinMin2
  input Values.Value v1;
  input Values.Value v2;
  output Values.Value outValue;
algorithm
  outValue := match (v1, v2)
    local
      Integer i1, i2;
      Real r1, r2;
      Boolean b1, b2;
      String s1, s2;

    case (Values.INTEGER(i1), Values.INTEGER(i2)) then Values.INTEGER(min(i1, i2));
    case (Values.REAL(r1), Values.REAL(r2)) then Values.REAL(min(r1, r2));
    case (Values.BOOL(b1), Values.BOOL(b2)) then Values.BOOL(b1 and b2);
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL())
      then if v1.index < v2.index then v1 else v2;
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        s1 := ValuesDump.valString(v1);
        s2 := ValuesDump.valString(v2);
        Debug.traceln("- Ceval.cevalBuiltinMin2 failed: min(" + s1 + ", " + s2 + ")");
      then
        fail();

  end match;
end cevalBuiltinMin2;

protected function cevalBuiltinMinArr "Helper function to cevalBuiltinMin."
  input Values.Value inValue;
  output Values.Value outValue;
protected
  list<Values.Value> vals;
algorithm
  Values.ARRAY(valueLst = vals) := inValue;
  outValue := cevalBuiltinMin2(v for v in vals);
end cevalBuiltinMinArr;

protected function cevalBuiltinRem "author: LP
  Evaluates the builtin rem operator"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv1,rv2,rvd,dr;
      Integer ri,ri1,ri2,ri_1,di;
      Variables env;
      DAE.Exp exp1,exp2;
      Boolean impl;
      Absyn.Msg msg;
      String exp1_str,exp2_str;
      SourceInfo info;

    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.REAL(rv1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.REAL(rv2) := ceval(env, exp2, impl, msg,numIter+1);
        Values.REAL(dr) := cevalBuiltinDiv(env,{exp1,exp2},impl,msg,numIter+1);
        rvd := rv1 - rv2 * dr;
      then
        Values.REAL(rvd);
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.INTEGER(ri) := ceval(env, exp1, impl, msg,numIter+1);
        rv1 := intReal(ri);
        Values.REAL(rv2) := ceval(env, exp2, impl, msg,numIter+1);
        Values.REAL(dr) := cevalBuiltinDiv(env,{exp1,exp2},impl,msg,numIter+1);
        rvd := rv1 - rv2 * dr;
      then
        Values.REAL(rvd);
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.REAL(rv1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.INTEGER(ri) := ceval(env, exp2, impl, msg,numIter+1);
        rv2 := intReal(ri);
        Values.REAL(dr) := cevalBuiltinDiv(env,{exp1,exp2},impl,msg,numIter+1);
        rvd := rv1 - rv2 * dr;
      then
        Values.REAL(rvd);
    case (env, {exp1,exp2}, impl, msg)
      algorithm
        Values.INTEGER(ri1) := ceval(env, exp1, impl, msg,numIter+1);
        Values.INTEGER(ri2) := ceval(env, exp2, impl, msg,numIter+1);
        Values.INTEGER(di) := cevalBuiltinDiv(env,{exp1,exp2},impl,msg,numIter+1);
        ri_1 := ri1 - ri2 * di;
      then
        Values.INTEGER(ri_1);
    case (env, {exp1,exp2}, impl, Absyn.MSG(info = info))
      algorithm
        Values.REAL(rv2) := ceval(env,exp2,impl,inMsg,numIter+1);
        true := (rv2 == 0.0);
        exp1_str := ExpressionBasics.printExpStr(exp1);
        exp2_str := ExpressionBasics.printExpStr(exp2);
        Error.addSourceMessage(Error.REM_ARG_ZERO, {exp1_str,exp2_str}, info);
      then
        fail();
    case (env, {exp1,exp2}, impl, Absyn.MSG(info = info))
      algorithm
        Values.INTEGER(ri2) := ceval(env, exp2, impl, inMsg,numIter+1);
        true := (ri2 == 0);
        exp1_str := ExpressionBasics.printExpStr(exp1);
        exp2_str := ExpressionBasics.printExpStr(exp2);
        Error.addSourceMessage(Error.REM_ARG_ZERO, {exp1_str,exp2_str}, info);
      then
        fail();
  end matchcontinue;
end cevalBuiltinRem;

protected function cevalBuiltinInteger "author: LP
  Evaluates the builtin integer operator"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv;
      Integer ri;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.REAL(rv) := ceval(env,exp,impl,msg,numIter+1);
        ri := realInt(rv);
      then
        Values.INTEGER(ri);
  end match;
end cevalBuiltinInteger;

protected function cevalBuiltinBoolean " @author: adrpo
  Evaluates the builtin boolean operator"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Real rv;
      Integer iv;
      Boolean bv;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
      Boolean b;
      Values.Value v;

    // real/integer/bool -> bool
    case (env, {exp}, impl, msg)
      algorithm
        v := ceval(env, exp, impl,  msg, numIter+1);
        b := match v
              case Values.REAL(rv) then not realEq(rv, 0.0);
              case Values.INTEGER(iv) then not intEq(iv, 0);
              case Values.BOOL(bv) then bv;
            end match;
      then
        Values.BOOL(b);

  end match;
end cevalBuiltinBoolean;

protected function cevalBuiltinRooted
"author: adrpo
  Evaluates the builtin rooted operator from MultiBody"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        _ := ceval(env,exp,impl,msg,numIter+1);
      then
        Values.BOOL(true);
  end match;
end cevalBuiltinRooted;

protected function cevalBuiltinIntegerEnumeration "author: LP
  Evaluates the builtin Integer operator"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  match (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      Integer ri;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
    case (env, {exp}, impl, msg)
      algorithm
        Values.ENUM_LITERAL(index = ri) := ceval(env,exp,impl,msg,numIter+1);
      then
        Values.INTEGER(ri);
  end match;
end cevalBuiltinIntegerEnumeration;

protected function cevalBuiltinDiagonal "This function generates a matrix{n,n} (A) of the vector {a,b,...,n}
  where the diagonal of A is the vector {a,b,...,n}
  ie A{1,1} == a, A{2,2} == b ..."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      list<Values.Value> vals;
      Integer dimension;
      Variables env;
      DAE.Exp exp;
      Boolean impl;
      Absyn.Msg msg;
      Values.Value res;
      SourceInfo info;
      Values.Value zero;
      DAE.Type ty;

    case (env, {exp}, impl, msg)
      algorithm
        DAE.T_ARRAY(ty=ty) := Expression.typeof(exp);
        Values.ARRAY(vals,{dimension}) := ceval(env,exp,impl,msg,numIter+1);
        zero := ValuesMake.makeZero(ty);
        res := Values.ARRAY(list(Values.ARRAY(list(if i==j then listGet(vals,i) else zero for i in 1:dimension),{dimension}) for j in 1:dimension), {dimension,dimension});
      then
        res;
    case (_, _, _, Absyn.MSG(info = info))
      algorithm
        Error.addSourceMessage(Error.COMPILER_ERROR,
          {"Could not evaluate diagonal. Ceval.cevalBuiltinDiagonal failed."}, info);
      then
        fail();
  end matchcontinue;
end cevalBuiltinDiagonal;

protected function cevalBuiltinCross "
  x,y => {x[2]*y[3]-x[3]*y[2],x[3]*y[1]-x[1]*y[3],x[1]*y[2]-x[2]*y[1]}"
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue:=
  matchcontinue (inEnv, inExpExpLst, inBoolean, inMsg)
    local
      list<Values.Value> xv,yv;
      Values.Value res;
      Variables env;
      DAE.Exp xe,ye;
      Boolean impl;
      Absyn.Msg msg;
      String str;
      SourceInfo info;

    case (env, {xe,ye}, impl, msg)
      algorithm
        Values.ARRAY(xv,{3}) := ceval(env,xe,impl,msg,numIter+1);
        Values.ARRAY(yv,{3}) := ceval(env,ye,impl,msg,numIter+1);
        res := ValuesUtil.crossProduct(xv,yv);
      then
        res;
    case (_, _, _, Absyn.MSG(info = info))
      algorithm
        str := "cross" + ExpressionBasics.printExpStr(DAE.TUPLE(inExpExpLst));
        Error.addSourceMessage(Error.FAILED_TO_EVALUATE_EXPRESSION, {str}, info);
      then
        fail();
  end matchcontinue;
end cevalBuiltinCross;

protected function cevalBuiltinTranspose2 "author: PA
  Helper function to cevalBuiltinTranspose"
  input list<Values.Value> inValuesValueLst1;
  input Integer inInteger2 "index";
  input list<Integer> inDims "dimension";
  output list<Values.Value> outValuesValueLst;
algorithm
  outValuesValueLst:=
  matchcontinue (inValuesValueLst1,inInteger2,inDims)
    local
      list<Values.Value> transposed_row,rest,vlst;
      Integer indx_1,indx,dim1;
    case (vlst,indx,(dim1::_)) guard indx <= dim1
      algorithm
        transposed_row := List.map1(vlst, ValuesUtil.nthArrayelt, indx);
        indx_1 := indx + 1;
        rest := cevalBuiltinTranspose2(vlst, indx_1, inDims);
      then
        (Values.ARRAY(transposed_row,inDims) :: rest);
    else {};
  end matchcontinue;
end cevalBuiltinTranspose2;

protected function cevalBuiltinSizeMatrix "Helper function for cevalBuiltinSize, for size(A) where A is a matrix."
  input Variables inEnv;
  input DAE.Exp inExp;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue :=
  matchcontinue (inEnv, inExp, inBoolean, inMsg)
    local
      DAE.Type tp;
      list<Integer> sizelst;
      Values.Value v;
      Variables env;
      DAE.ComponentRef cr;
      Boolean impl;
      Absyn.Msg msg;
      DAE.Exp exp;
      DAE.Dimensions dims;

    // size(cr)
    case (env, DAE.CREF(componentRef = cr as DAE.CREF_IDENT(subscriptLst = {})), _, _)
      algorithm
        VARIABLE(ty = tp) := lookupVariable(cr.ident, env);
        sizelst := Types.getDimensionSizes(tp);
        v := ValuesUtil.intlistToValue(sizelst);
      then
        v;

    // For matrix expressions: [1,2;3,4]
    case (_, DAE.MATRIX(ty = DAE.T_ARRAY(dims = dims)), _, _)
      algorithm
        sizelst := List.map(dims, Expression.dimensionSize);
        v := ValuesUtil.intlistToValue(sizelst);
      then
        v;

    // For other matrix expressions e.g. on array form: {{1,2},{3,4}}
    case (env, exp, impl, msg)
      algorithm
        Values.ARRAY(dimLst=sizelst) := ceval(env, exp, impl, msg,numIter+1);
        v := ValuesUtil.intlistToValue(sizelst);
      then
        v;
  end matchcontinue;
end cevalBuiltinSizeMatrix;

protected function cevalBuiltinFail
  "This function constant evaluates calls to the fail() function."
  input Variables inEnv;
  input list<DAE.Exp> inExpl;
  input Boolean inImpl;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue := Values.META_FAIL();
end cevalBuiltinFail;

protected function cevalBuiltinFill
  "This function constant evaluates calls to the fill function."
  input Variables inEnv;
  input list<DAE.Exp> inExpl;
  input Boolean inImpl;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue :=
  match inExpl
    local
      DAE.Exp fill_exp;
      list<DAE.Exp> dims;
      Values.Value fill_val;
    case fill_exp :: dims
      algorithm
        fill_val := ceval(inEnv, fill_exp, inImpl, inMsg, numIter+1);
        fill_val := cevalBuiltinFill2(inEnv, fill_val, dims, inImpl, inMsg, numIter);
      then
        fill_val;
  end match;
end cevalBuiltinFill;

protected function cevalBuiltinFill2
  input Variables inEnv;
  input Values.Value inFillValue;
  input list<DAE.Exp> inDims;
  input Boolean inImpl;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue :=
  match inDims
    local
      DAE.Exp dim;
      list<DAE.Exp> rest_dims;
      Integer int_dim;
      list<Integer> array_dims;
      Values.Value fill_value;
      list<Values.Value> fill_vals;

    case {} then inFillValue;

    case dim :: rest_dims
      algorithm
        fill_value := cevalBuiltinFill2(inEnv, inFillValue,
          rest_dims, inImpl, inMsg, numIter);
        Values.INTEGER(int_dim) := ceval(inEnv, dim, inImpl, inMsg, numIter+1);
        fill_vals := List.fill(fill_value, int_dim);
        array_dims := ValuesUtil.valueDimensions(fill_value);
        array_dims := int_dim :: array_dims;
      then
        Values.ARRAY(fill_vals, array_dims);
  end match;
end cevalBuiltinFill2;

protected function cevalRelation
  "Performs the arithmetic relation check and gives a boolean result."
  input Values.Value inValue1;
  input DAE.Operator inOperator;
  input Values.Value inValue2;
  output Values.Value outValue;
protected
  Boolean result;
algorithm
  result := matchcontinue inOperator
    case DAE.GREATER()   then cevalRelationLess(inValue2, inValue1);
    case DAE.LESS()      then cevalRelationLess(inValue1, inValue2);
    case DAE.LESSEQ()    then cevalRelationLessEq(inValue1, inValue2);
    case DAE.GREATEREQ() then cevalRelationGreaterEq(inValue1, inValue2);
    case DAE.EQUAL()     then cevalRelationEqual(inValue1, inValue2);
    case DAE.NEQUAL()    then cevalRelationNotEqual(inValue1, inValue2);

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("- Ceval.cevalRelation failed on: " +
          ValuesDump.printValStr(inValue1) +
          ExpressionDump.relopSymbol(inOperator) +
          ValuesDump.printValStr(inValue2));
      then
        fail();
  end matchcontinue;

  outValue := Values.BOOL(result);
end cevalRelation;

protected function cevalRelationLess
  "Returns whether the first value is less than the second value."
  input Values.Value inValue1;
  input Values.Value inValue2;
  output Boolean result;
algorithm
  result := match(inValue1, inValue2)
    case (Values.STRING(),       Values.STRING())       then (stringCompare(inValue1.string, inValue2.string) < 0);
    case (Values.BOOL(),         Values.BOOL())         then (inValue1.boolean < inValue2.boolean);
    case (Values.INTEGER(),      Values.INTEGER())      then (inValue1.integer < inValue2.integer);
    case (Values.REAL(),         Values.REAL())         then (inValue1.real < inValue2.real);
    case (Values.INTEGER(),      Values.REAL())         then (intReal(inValue1.integer) < inValue2.real);
    case (Values.REAL(),         Values.INTEGER())      then (inValue1.real < intReal(inValue2.integer));
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL()) then (inValue1.index < inValue2.index);
    case (Values.ENUM_LITERAL(), Values.INTEGER())      then (inValue1.index < inValue2.integer);
    case (Values.INTEGER(),      Values.ENUM_LITERAL()) then (inValue1.integer < inValue2.index);
  end match;
end cevalRelationLess;

protected function cevalRelationLessEq
  "Returns whether the first value is less than or equal to the second value."
  input Values.Value inValue1;
  input Values.Value inValue2;
  output Boolean result;
algorithm
  result := match(inValue1, inValue2)
    case (Values.STRING(),       Values.STRING())       then (stringCompare(inValue1.string, inValue2.string) <= 0);
    case (Values.BOOL(),         Values.BOOL())         then (inValue1.boolean <= inValue2.boolean);
    case (Values.INTEGER(),      Values.INTEGER())      then (inValue1.integer <= inValue2.integer);
    case (Values.REAL(),         Values.REAL())         then (inValue1.real <= inValue2.real);
    case (Values.INTEGER(),      Values.REAL())         then (intReal(inValue1.integer) <= inValue2.real);
    case (Values.REAL(),         Values.INTEGER())      then (inValue1.real <= intReal(inValue2.integer));
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL()) then (inValue1.index <= inValue2.index);
    case (Values.ENUM_LITERAL(), Values.INTEGER())      then (inValue1.index <= inValue2.integer);
    case (Values.INTEGER(),      Values.ENUM_LITERAL()) then (inValue1.integer <= inValue2.index);
  end match;
end cevalRelationLessEq;

protected function cevalRelationGreaterEq
  "Returns whether the first value is greater than or equal to the second value."
  input Values.Value inValue1;
  input Values.Value inValue2;
  output Boolean result;
algorithm
  result := match(inValue1, inValue2)
    case (Values.STRING(),       Values.STRING())       then (stringCompare(inValue1.string, inValue2.string) >= 0);
    case (Values.BOOL(),         Values.BOOL())         then (inValue1.boolean >= inValue2.boolean);
    case (Values.INTEGER(),      Values.INTEGER())      then (inValue1.integer >= inValue2.integer);
    case (Values.REAL(),         Values.REAL())         then (inValue1.real >= inValue2.real);
    case (Values.INTEGER(),      Values.REAL())         then (intReal(inValue1.integer) >= inValue2.real);
    case (Values.REAL(),         Values.INTEGER())      then (inValue1.real >= intReal(inValue2.integer));
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL()) then (inValue1.index >= inValue2.index);
    case (Values.ENUM_LITERAL(), Values.INTEGER())      then (inValue1.index >= inValue2.integer);
    case (Values.INTEGER(),      Values.ENUM_LITERAL()) then (inValue1.integer >= inValue2.index);
  end match;
end cevalRelationGreaterEq;

protected function cevalRelationEqual
  "Returns whether the first value is equal to the second value."
  input Values.Value inValue1;
  input Values.Value inValue2;
  output Boolean result;
algorithm
  result := match(inValue1, inValue2)
    case (Values.STRING(),       Values.STRING())       then (stringCompare(inValue1.string, inValue2.string) == 0);
    case (Values.BOOL(),         Values.BOOL())         then (inValue1.boolean == inValue2.boolean);
    case (Values.INTEGER(),      Values.INTEGER())      then (inValue1.integer == inValue2.integer);
    case (Values.REAL(),         Values.REAL())         then (inValue1.real == inValue2.real);
    case (Values.INTEGER(),      Values.REAL())         then (intReal(inValue1.integer) == inValue2.real);
    case (Values.REAL(),         Values.INTEGER())      then (inValue1.real == intReal(inValue2.integer));
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL()) then (inValue1.index == inValue2.index);
    case (Values.ENUM_LITERAL(), Values.INTEGER())      then (inValue1.index == inValue2.integer);
    case (Values.INTEGER(),      Values.ENUM_LITERAL()) then (inValue1.integer == inValue2.index);
  end match;
end cevalRelationEqual;

protected function cevalRelationNotEqual
  "Returns whether the first value is not equal to the second value."
  input Values.Value inValue1;
  input Values.Value inValue2;
  output Boolean result;
algorithm
  result := match(inValue1, inValue2)
    case (Values.STRING(),       Values.STRING())       then (stringCompare(inValue1.string, inValue2.string) <> 0);
    case (Values.BOOL(),         Values.BOOL())         then (inValue1.boolean <> inValue2.boolean);
    case (Values.INTEGER(),      Values.INTEGER())      then (inValue1.integer <> inValue2.integer);
    case (Values.REAL(),         Values.REAL())         then (inValue1.real <> inValue2.real);
    case (Values.INTEGER(),      Values.REAL())         then (intReal(inValue1.integer) <> inValue2.real);
    case (Values.REAL(),         Values.INTEGER())      then (inValue1.real <> intReal(inValue2.integer));
    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL()) then (inValue1.index <> inValue2.index);
    case (Values.ENUM_LITERAL(), Values.INTEGER())      then (inValue1.index <> inValue2.integer);
    case (Values.INTEGER(),      Values.ENUM_LITERAL()) then (inValue1.integer <> inValue2.index);
  end match;
end cevalRelationNotEqual;

function cevalRange
  input Variables env;
  input DAE.Exp rangeExp;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Values.Value outValue;
protected
  DAE.Exp start;
  Option<DAE.Exp> step;
  DAE.Exp stop;
  DAE.Type range_ty;
  Values.Value vstart, vstop;
  Integer istep;
  Real rstep;
  list<Values.Value> arr;
algorithm
  DAE.RANGE(ty = range_ty, start = start, step = step, stop = stop) := rangeExp;
  vstart := ceval(env, start, impl, msg, numIter + 1);
  vstop := ceval(env, stop, impl, msg, numIter + 1);

  arr := match (vstart, vstop)
    case (Values.BOOL(), Values.BOOL())
      then list(ValuesMake.makeBoolean(b) for b in
                ExpressionSimplify.simplifyRangeBool(vstart.boolean, vstop.boolean));

    case (Values.INTEGER(), Values.INTEGER())
      algorithm
        if isSome(step) then
          Values.INTEGER(istep) := ceval(env, Util.getOption(step), impl, msg, numIter + 1);
        else
          istep := 1;
        end if;
      then
        list(ValuesMake.makeInteger(i) for i in
             ExpressionSimplify.simplifyRange(vstart.integer, istep, vstop.integer));

    case (Values.ENUM_LITERAL(), Values.ENUM_LITERAL())
      then cevalRangeEnum(vstart.index, vstop.index, Types.arrayElementType(range_ty));

    case (Values.REAL(), Values.REAL())
      algorithm
        if isSome(step) then
          Values.REAL(rstep) := ceval(env, Util.getOption(step), impl, msg, numIter + 1);
        else
          rstep := 1.0;
        end if;
      then
        list(ValuesMake.makeReal(r) for r in
             ExpressionSimplify.simplifyRangeReal(vstart.real, rstep, vstop.real));

  end match;

  outValue := ValuesMake.makeArray(arr);
end cevalRange;

public function cevalRangeEnum
  "Evaluates a range expression on the form enum.lit1 : enum.lit2"
  input Integer startIndex;
  input Integer stopIndex;
  input DAE.Type enumType;
  output list<Values.Value> enumValList;
algorithm
  enumValList := match enumType
    local
      Absyn.Path enum_type;
      list<String> enum_names;
      list<Absyn.Path> enum_paths;
      list<Values.Value> enum_values;
    case DAE.T_ENUMERATION(path = enum_type, names = enum_names) guard startIndex <= stopIndex
      algorithm
        enum_names := List.sublist(enum_names, startIndex, (stopIndex - startIndex) + 1);
        enum_paths := List.map(enum_names, AbsynUtil.makeIdentPathFromString);
        enum_paths := List.map1r(enum_paths, AbsynUtil.joinPaths, enum_type);
        (enum_values, _) := List.mapFold(enum_paths, makeEnumValue, startIndex);
      then
        enum_values;
  end match;
end cevalRangeEnum;

protected function makeEnumValue
  input Absyn.Path name;
  input Integer index;
  output Values.Value enumValue;
  output Integer newIndex;
algorithm
  enumValue := Values.ENUM_LITERAL(name, index);
  newIndex := index + 1;
end makeEnumValue;

public function cevalList "This function does constant
  evaluation on a list of expressions."
  input Variables inEnv;
  input list<DAE.Exp> inExpExpLst;
  input Boolean inBoolean;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output list<Values.Value> outValuesValueLst = {};
protected
  list<DAE.Exp> expLstNew = inExpExpLst;
  Values.Value v;
algorithm
  for exp in expLstNew loop
    v := ceval(inEnv, exp, inBoolean, inMsg, numIter+1);
    outValuesValueLst := v :: outValuesValueLst;
  end for;
  outValuesValueLst := listReverseInPlace(outValuesValueLst);
end cevalList;

public function cevalCref
  "Evaluates a component reference to a variable in inEnv."
  input Variables inEnv;
  input DAE.ComponentRef inComponentRef;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
protected
  Option<Variable> var;
algorithm
  var := UnorderedMap.get(ComponentReferenceBasics.crefFirstIdent(inComponentRef), inEnv.variables);

  outValue := match (var, inBoolean, inMsg)
    local
      Values.Value v;
      SourceInfo info;

    case (SOME(VARIABLE(value = SOME(v))), _, _)
      then cevalCrefValue(inEnv, inComponentRef, v, inBoolean, inMsg, numIter);

    case (NONE(), false, Absyn.MSG(info = info))
      algorithm
        Error.addSourceMessage(Error.LOOKUP_VARIABLE_ERROR,
          {ComponentReferenceBasics.printComponentRefStr(inComponentRef), inEnv.scope}, info);
      then
        fail();
  end match;
end cevalCref;

protected function cevalCrefValue
  "Applies the subscripts and the record fields of a component reference to
   the value of its first identifier."
  input Variables inEnv;
  input DAE.ComponentRef inCref;
  input Values.Value inValue;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue := match inCref
    local
      Values.Value v;
      list<Values.Value> vals;
      list<String> names;

    case DAE.CREF_IDENT()
      then cevalSubscriptValue(inEnv, inCref.subscriptLst, inValue, impl, msg, numIter + 1);

    case DAE.CREF_QUAL()
      algorithm
        Values.RECORD(orderd = vals, comp = names) :=
          cevalSubscriptValue(inEnv, inCref.subscriptLst, inValue, impl, msg, numIter + 1);
        v := listGet(vals, List.position(ComponentReferenceBasics.crefFirstIdent(inCref.componentRef), names));
      then
        cevalCrefValue(inEnv, inCref.componentRef, v, impl, msg, numIter);
  end match;
end cevalCrefValue;

public function cevalSubscriptValue "Applies subscripts to array values to extract array elements."
  input Variables inEnv;
  input list<DAE.Subscript> inExpSubscriptLst "subscripts to extract";
  input Values.Value inValue;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter;
  output Values.Value outValue;
algorithm
  outValue := match (inEnv, inExpSubscriptLst, inValue, inBoolean, inMsg)
    local
      Integer n;
      Values.Value subval,res,v;
      Variables env;
      DAE.Exp exp;
      list<DAE.Subscript> subs;
      list<Values.Value> lst,sliceLst,subvals;
      list<Integer> slice;
      Boolean impl;
      Absyn.Msg msg;

    // we have a subscript which is an index or an enumeration literal scalar, try to constant evaluate it
    case (env, (DAE.INDEX(exp = exp) :: subs), Values.ARRAY(valueLst = lst), impl, msg)
      algorithm
        v := ceval(env, exp, impl, msg,numIter+1);
        n := match v
             case Values.INTEGER(n) then n;
             case Values.ENUM_LITERAL(index = n) then n;
            end match;
        subval := listGet(lst, n);
        res := cevalSubscriptValue(env, subs, subval, impl,msg,numIter+1);
      then
        res;

    // slices
    case (env, (DAE.SLICE(exp = exp) :: subs), Values.ARRAY(valueLst = lst), impl, msg)
      algorithm
        Values.ARRAY(valueLst = sliceLst) := ceval(env, exp, impl,msg,numIter+1);
        slice := List.map(sliceLst, ValuesUtil.valueInteger);
        subvals := List.map1r(slice, listGet, lst);
        lst := cevalSubscriptValueList(env, subs, subvals, impl,msg,numIter);
        res := ValuesMake.makeArray(lst);
      then
        res;

    // we have a wholedim, apply the rest of the subscripts to each element of the array.
    case (env, (DAE.WHOLEDIM() :: subs), subval as Values.ARRAY(), impl, msg)
      algorithm
        if listEmpty(subs) then
          // If the wholedim is the last subscript we can just return the value as it is.
          res := subval;
        else
          lst := cevalSubscriptValueList(env, subs, subval.valueLst, impl, msg, numIter+1);
          res := ValuesMake.makeArray(lst);
        end if;
      then
        res;

    // we have no subscripts but we have a value, return it
    case (_, {}, v, _, _) then v;
  end match;
end cevalSubscriptValue;

protected function cevalSubscriptValueList "Applies subscripts to array values to extract array elements."
  input Variables inEnv;
  input list<DAE.Subscript> inExpSubscriptLst "subscripts to extract";
  input list<Values.Value> inValue;
  input Boolean inBoolean "impl";
  input Absyn.Msg inMsg;
  input Integer numIter;
  output list<Values.Value> outValue;
algorithm
  outValue :=
  match (inEnv, inExpSubscriptLst, inValue, inBoolean, inMsg)
    local
      Values.Value subval,res;
      Variables env;
      list<Values.Value> lst,subvals;
      Boolean impl;
      Absyn.Msg msg;
      list<DAE.Subscript> subs;
    case (_, _, {}, _, _) then {};
    case (env, subs, subval::subvals, impl, msg)
      algorithm
        res := cevalSubscriptValue(env, subs, subval, impl,msg,numIter+1);
        lst := cevalSubscriptValueList(env, subs, subvals, impl,msg,numIter);
      then
        res::lst;
  end match;
end cevalSubscriptValueList;

protected function cevalReduction
  "Help function to ceval. Evaluates reductions calls, such as
    'sum(i for i in 1:5)'"
  input Variables inEnv;
  input Absyn.Path opPath;
  input Option<Values.Value> inCurValue;
  input DAE.Exp exp;
  input DAE.Type exprType;
  input String foldName;
  input String resultName;
  input Option<DAE.Exp> foldExp;
  input list<String> iteratorNames;
  input list<list<Values.Value>> inValueMatrix;
  input list<DAE.Type> iterTypes;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Option<Values.Value> result;
algorithm
  result := match (inEnv, opPath, inCurValue, inValueMatrix)
    local
      list<Values.Value> vals;
      Variables new_env,env;
      list<Integer> dims;
      list<list<Values.Value>> valueMatrix;
      Option<Values.Value> curValue;

    case (_, Absyn.IDENT("array"), SOME(Values.ARRAY(vals,dims)), {})
      algorithm
        vals := listReverse(vals);
      then SOME(Values.ARRAY(vals,dims));

    case (_, _, curValue, {})
      then curValue;

    case (env, _, curValue, vals :: valueMatrix)
      algorithm
        // Bind the iterator
        // print("iterators: " + stringDelimitList(list(ValuesDump.valString(v) for v in vals), ",") + "\n");
        new_env := extendFrameForIterators(env, iteratorNames, vals, iterTypes);
        // Calculate var1 of the folding function
        curValue := cevalReductionEvalAndFold(new_env, opPath, curValue, exp, exprType, foldName, resultName, foldExp, impl, msg,numIter+1);
        // Fold the rest of the reduction
        curValue := cevalReduction(env, opPath, curValue, exp, exprType, foldName, resultName, foldExp, iteratorNames, valueMatrix, iterTypes, impl, msg,numIter);
      then curValue;
  end match;
end cevalReduction;

protected function cevalReductionEvalAndFold "Evaluate the reduction body and fold"
  input Variables inEnv;
  input Absyn.Path opPath;
  input Option<Values.Value> inCurValue;
  input DAE.Exp exp;
  input DAE.Type exprType;
  input String foldName;
  input String resultName;
  input Option<DAE.Exp> foldExp;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Option<Values.Value> result;
algorithm
  result := match (inEnv, inCurValue)
    local
      Values.Value value;
      Option<Values.Value> curValue;
      Variables env;

    case (env, curValue)
      algorithm
        value := ceval(env, exp, impl, msg,numIter+1);
        // print("cevalReductionEval: " + ExpressionBasics.printExpStr(exp) + " => " + ValuesDump.valString(value) + "\n");
        result := cevalReductionFold(env, opPath, curValue, value, foldName, resultName, foldExp, exprType, impl, msg,numIter);
        // print("cevalReductionEval => " + Util.applyOptionOrDefault(result, ValuesDump.valString, "") + "\n");
      then result;
  end match;
end cevalReductionEvalAndFold;

protected function cevalReductionFold "Fold the reduction body"
  input Variables inEnv;
  input Absyn.Path opPath;
  input Option<Values.Value> inCurValue;
  input Values.Value inValue;
  input String foldName;
  input String resultName;
  input Option<DAE.Exp> foldExp;
  input DAE.Type exprType;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output Option<Values.Value> result;
algorithm
  result := match (opPath,inCurValue,foldExp)
    local
      DAE.Exp exp;
      Values.Value value;

    case (Absyn.IDENT("array"),SOME(value),_)
      algorithm
        value := valueArrayCons(inValue,value);
      then SOME(value);
    case (_,NONE(),_)
      then SOME(inValue);

    case (_,SOME(value),SOME(exp))
      algorithm
        // print("cevalReductionFold " + ExpressionBasics.printExpStr(exp) + ", " + ValuesDump.valString(inValue) + ", " + ValuesUtil.valString(value) + "\n");
        /* TODO: Store the actual types somewhere... */
        addVariable(foldName, exprType, SOME(inValue), inEnv);
        addVariable(resultName, exprType, SOME(value), inEnv);
        value := ceval(inEnv, exp, impl, msg,numIter+1);
      then SOME(value);
  end match;
end cevalReductionFold;

protected function valueArrayCons
  "Returns the cons of two values. Used by cevalReduction for array reductions."
  input Values.Value v1;
  input Values.Value v2;
  output Values.Value res;
algorithm
  res := match v2
    local
      list<Values.Value> vals;
      Integer dim_size;
      list<Integer> rest_dims;

    case Values.ARRAY(valueLst = vals, dimLst = dim_size :: rest_dims)
      algorithm
        dim_size := dim_size + 1;
      then
        Values.ARRAY(v1 :: vals, dim_size :: rest_dims);

    else Values.ARRAY({v1, v2}, {2});
  end match;
end valueArrayCons;

protected function cevalReductionIterators
  input Variables inEnv;
  input list<DAE.ReductionIterator> inIterators;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output list<list<Values.Value>> vals = {};
  output list<String> names = {};
  output list<Integer> dims = {};
  output list<DAE.Type> tys = {};
protected
  Values.Value val;
  list<Values.Value> iterVals;
  DAE.Type ty;
  String id;
  DAE.Exp exp;
  Option<DAE.Exp> guardExp;
algorithm
  for iter in inIterators loop
    DAE.REDUCTIONITER(id, exp, guardExp, ty) := iter;
    val := ceval(inEnv, exp, impl, msg, numIter+1);
    iterVals := ValuesUtil.arrayOrListVals(val, true);
    iterVals := filterReductionIterator(inEnv, id, ty, iterVals, guardExp, impl, msg, numIter);

    vals := iterVals :: vals;
    names := id :: names;
    dims := listLength(iterVals) :: dims;
    tys := ty :: tys;
  end for;
end cevalReductionIterators;

protected function filterReductionIterator
  input Variables inEnv;
  input String id;
  input DAE.Type ty;
  input list<Values.Value> inVals;
  input Option<DAE.Exp> guardExp;
  input Boolean impl;
  input Absyn.Msg msg;
  input Integer numIter;
  output list<Values.Value> outVals = {};
protected
  DAE.Exp exp;
  Boolean b;
  list<tuple<String, Option<Variable>>> saved;
algorithm
  if isNone(guardExp) then
    outVals := inVals;
    return;
  end if;

  SOME(exp) := guardExp;
  saved := saveVariables({id}, inEnv);

  try
    for val in inVals loop
      addVariable(id, ty, SOME(val), inEnv);
      Values.BOOL(b) := ceval(inEnv, exp, impl, msg, numIter + 1);

      if b then
        outVals := val :: outVals;
      end if;
    end for;
  else
    restoreVariables(saved, inEnv);
    fail();
  end try;

  restoreVariables(saved, inEnv);
  outVals := listReverseInPlace(outVals);
end filterReductionIterator;
protected function extendFrameForIterators
  input Variables inEnv;
  input list<String> inNames;
  input list<Values.Value> inVals;
  input list<DAE.Type> inTys;
  output Variables outEnv = inEnv;
algorithm
  _ := match (inNames, inVals, inTys)
    local
      String name;
      Values.Value val;
      DAE.Type ty;
      list<String> names;
      list<Values.Value> vals;
      list<DAE.Type> tys;

    case ({}, {}, {}) then ();
    case (name :: names, val :: vals, ty :: tys)
      algorithm
        addVariable(name, ty, SOME(val), inEnv);
        extendFrameForIterators(inEnv, names, vals, tys);
      then ();
  end match;
end extendFrameForIterators;
protected function backpatchArrayReduction
  input Absyn.Path path;
  input Absyn.ReductionIterType iterType;
  input Values.Value inValue;
  input list<Integer> dims;
  output Values.Value outValue;
algorithm
  outValue := match (path,iterType,inValue,dims)
    local
      list<Values.Value> vals;
      Values.Value value;
    case (_,_,value,{_}) then value;
    case (Absyn.IDENT("array"),Absyn.COMBINE(),Values.ARRAY(valueLst=vals),_)
      algorithm
        value := backpatchArrayReduction3(vals,listReverse(dims),ValuesMake.makeArray);
        // print(ValuesDump.valString(value));print("\n");
      then value;
    else inValue;
  end match;
end backpatchArrayReduction;

protected function backpatchArrayReduction3
  input list<Values.Value> inVals;
  input list<Integer> inDims;
  input Func makeSequence;
  output Values.Value outValue;
  partial function Func
    input list<Values.Value> inVals;
    output Values.Value outVal;
  end Func;
algorithm
  outValue := match (inVals, inDims)
    local
      Integer dim;
      list<list<Values.Value>> valMatrix;
      Values.Value value;
      list<Values.Value> vals;
      list<Integer> dims;

    case (vals, {_})
      algorithm
        value := makeSequence(vals);
      then value;
    case (vals, dim::dims)
      algorithm
        // Split into the smallest of the arrays
        // print("into sublists of length: " + intString(dim) + " from length=" + intString(listLength(vals)) + "\n");
        valMatrix := List.partition(vals,dim);
        // print("output has length=" + intString(listLength(valMatrix)) + "\n");
        vals := List.map(valMatrix,makeSequence);
        value := backpatchArrayReduction3(vals,dims,makeSequence);
      then value;
  end match;
end backpatchArrayReduction3;

public function cevalSimple
  input DAE.Exp exp;
  output Values.Value val;
algorithm
  val := ceval(noVariables(),exp,false,Absyn.MSG(Absyn.dummyInfo),0);
end cevalSimple;

public function cevalSimpleWithFunctionTreeReturnExp
  input DAE.Exp exp;
  input AvlTreePathFunction.Tree functions;
  output DAE.Exp oexp;
protected
  Values.Value val;
algorithm
  val := ceval(noVariables(functions), exp, false, Absyn.MSG(Absyn.dummyInfo),0);
  oexp := ValuesUtil.valueExp(val, SOME(exp));
end cevalSimpleWithFunctionTreeReturnExp;

protected function makeReductionAllCombinations
  input list<list<Values.Value>> inValMatrix;
  input Absyn.ReductionIterType rtype;
  output list<list<Values.Value>> valMatrix;
algorithm
  valMatrix := match rtype
    case Absyn.COMBINE() then listReverse(List.allCombinations(inValMatrix,SOME(100000),Absyn.dummyInfo));
    case Absyn.THREAD() then listReverse(List.transposeList(inValMatrix));
  end match;
end makeReductionAllCombinations;

annotation(__OpenModelica_Interface="frontend");
end Ceval;

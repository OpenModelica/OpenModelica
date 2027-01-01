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

encapsulated package EvaluateFunctions
" file:        EvaluateFunctions.mo
  package:     EvaluateFunctions
  description: This package contains functions to evaluate modelica functions completely or partially"

public import Absyn;
public import BackendDAE;
public import DAE;
public import BackendVarTransform;

protected import AbsynUtil;
protected import BackendDump;
protected import BackendEquation;
protected import ComponentReference;
protected import ComponentReferenceBasics;
protected import DAEUtil;
protected import AvlTreePathFunction;
protected import DAEDump;
protected import Expression;
protected import ExpressionBasics;
protected import ExpressionDump;
protected import ExpressionSimplify;
protected import Flags;
protected import List;
protected import Pointer;
protected import Types;
protected import Util;
protected import UnorderedSet;


// =============================================================================
// TODO:
// - evaluation of for-loops
// - evaluation of while-loops
// - evaluation of xOut := funcCall1(funcCall2(xIn[1]));  with funcCall2(xIn[1]) = xIn[1,2] for example have a look at Media.Examples.ReferenceAir.MoistAir
// - evaluation of BackendDAE.ARRAY_EQUATION
// =============================================================================

// =============================================================================
// type definitions
//
// =============================================================================

public uniontype FuncInfo "store informations when traversing the statements and evaluate the function calls"
  record FUNCINFO
    BackendVarTransform.VariableReplacements repl;
    AvlTreePathFunction.Tree funcTree;
  end FUNCINFO;
end FuncInfo;

public uniontype Variability
  record CONST end CONST;
    record VARIABLE end VARIABLE;
end Variability;

public uniontype CallSignature
  record SIGNATURE
    Absyn.Path path;
    list<Variability> inputsVari;//not scalar, take records, arrays, calls as a single input variability
    Boolean canBeEvaluated;
  end SIGNATURE;
end CallSignature;

// =============================================================================
// caching of already evaluated functions
//
// =============================================================================

protected function checkCallSignatureForExp
  input DAE.Exp expIn;
  input list<CallSignature> signLst;
  output Boolean continueEval;
protected
  CallSignature signature;
algorithm
  continueEval := true;
  signature := getCallSignatureForCall(expIn);
  if List.isMemberOnTrue(signature,signLst,callSignatureIsEqual) then
    SIGNATURE(canBeEvaluated = continueEval) := List.getMemberOnTrue(signature,signLst,callSignatureIsEqual);
  end if;
end checkCallSignatureForExp;

protected function callSignatureIsEqual"outputs true if 2 CallSignatures are equal"
  input CallSignature signat1;
  input CallSignature signat2;
  output Boolean isEqual;
protected
  Absyn.Path path1,path2;
  list<Variability> vari1,vari2;
algorithm
  SIGNATURE(path=path1, inputsVari=vari1) := signat1;
  SIGNATURE(path=path2, inputsVari=vari2) := signat2;
  isEqual := false;
  if AbsynUtil.pathEqual(path1,path2) then
    if List.isEqualOnTrue(vari1,vari2,VariabilityIsEqual) then
      isEqual := true;
    end if;
  end if;
end callSignatureIsEqual;

protected function VariabilityIsEqual"outputs true if 2 Variabilites are equal"
  input Variability vari1;
  input Variability vari2;
  output Boolean isEqual;
algorithm
  isEqual := match(vari1,vari2)
    case(CONST(),CONST())
      then true;
    case(VARIABLE(),VARIABLE())
      then true;
    else
      then false;
   end match;
end VariabilityIsEqual;

protected function getCallSignatureForCall"determines the callSignature for a function call expression"
  input DAE.Exp callExpIn;
  output CallSignature signatureOut;
protected
  Absyn.Path path;
  list<DAE.Exp> expLst;
  list<Variability> vari;
algorithm
  try
    DAE.CALL(path=path, expLst=expLst) := callExpIn;
    vari := List.map(expLst,getVariabilityForExp);
    signatureOut := SIGNATURE(path,vari,true);
  else
    print("evalFunc.getCallSignatureForCall failed for :\n"+ExpressionBasics.printExpStr(callExpIn)+"\n");
    fail();
  end try;
end getCallSignatureForCall;

protected function getVariabilityForExp"determines if the exp is either constant or variable"
  input DAE.Exp expIn;
  output Variability variOut;
algorithm
  variOut := match expIn
    local
      Variability vari;
  case DAE.ICONST()
    then CONST();
  case DAE.RCONST()
    then CONST();
  case DAE.SCONST()
    then CONST();
  case DAE.BCONST()
    then CONST();
  case DAE.CLKCONST()
    then CONST();
  case DAE.ENUM_LITERAL()
    then CONST();
  case DAE.CREF()
    then VARIABLE();
  case DAE.BINARY()
    algorithm
      if Expression.isConst(expIn) then
        vari := CONST();
      else
        vari:=VARIABLE(); end if;
    then vari;
  case DAE.UNARY()
   algorithm
      if Expression.isConst(expIn) then vari := CONST();
      else vari:=VARIABLE(); end if;
    then vari;
  case DAE.LBINARY()
    algorithm
      if Expression.isConst(expIn) then vari := CONST();
      else vari:=VARIABLE(); end if;
    then vari;
  case DAE.LUNARY()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.RELATION()
    then VARIABLE();
  case DAE.IFEXP()
    then VARIABLE();
  case DAE.CALL()
    then VARIABLE();
  case DAE.RECORD()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.PARTEVALFUNCTION()
    then VARIABLE();
  case DAE.ARRAY()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.MATRIX()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.RANGE()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.TUPLE()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.CAST()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.ASUB()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.TSUB()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.RSUB()
    algorithm
    if Expression.isConst(expIn) then vari := CONST();
    else vari:=VARIABLE(); end if;
    then vari;
  case DAE.SIZE()
    then VARIABLE();
  case DAE.EMPTY()
    then VARIABLE();
  case DAE.REDUCTION()
    then VARIABLE();
  else
     VARIABLE();
  end match;
end getVariabilityForExp;

// =============================================================================
// evaluate functions
//
// =============================================================================

public function evaluateConstantFunctionCallExp"checks if the expression is a call and can be evaluated to a constant value.
the output is either a constant expression or the input exp. no partial evaluation is performed in here."
  input DAE.Exp expIn;
  input AvlTreePathFunction.Tree funcsIn;
  input Boolean evalConstArgsOnly;
  input Integer recursionLimit;
  output DAE.Exp expOut;
algorithm
  expOut := matchcontinue expIn
    local
      Absyn.Path path;
      BackendVarTransform.VariableReplacements repl;
      DAE.CallAttributes attr1;
      DAE.Exp exp;
      DAE.Function func;
      list<DAE.Element> elements, protectVars, algs, allInputs, allOutputs;
      list<DAE.Exp> exps, exps0;
      list<DAE.Subscript> sub;
      list<list<DAE.Exp>> scalarExp;
      list<Option<DAE.Exp>> outputs;

  case DAE.CALL(path=path, expLst=exps0)
    algorithm
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("\nStart constant evaluation of expression: "+ExpressionBasics.printExpStr(expIn)+"\n\n");
        end if;

        true := recursionLimit > 0;

        if evalConstArgsOnly then
          true := Expression.isConstWorkList(exps0);
        end if;

        // get the elements of the function and the algorithms
        SOME(func) := AvlTreePathFunction.get(funcsIn,path);
        // fail if is an external function!
        false := DAEUtil.isExtFunction(func);
        elements := DAEUtil.getFunctionElements(func);

        // get the input exps from the call
        exps := list(evaluateConstantFunctionCallExp(e, funcsIn, evalConstArgsOnly, recursionLimit) for e in exps0);
        scalarExp := List.map1(exps, expandComplexExpressions, funcsIn);

        if listEmpty(elements) and DAEUtil.funcIsRecord(func) then  // its a record
        //-----------------------its a record-----------------------
          expOut := DAE.TUPLE(List.flatten(scalarExp));
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then print("\nIts a record.\n");
        end if;
        else
        //-----------------------its a function call-----------------------

        allInputs := List.filterOnTrue(elements,DAEUtil.isInputVar);
        protectVars := List.filterOnTrue(elements,DAEUtil.isProtectedVar);
        algs := List.filterOnTrue(elements,DAEUtil.isAlgorithm);
        allOutputs := List.filterOnTrue(elements,DAEUtil.isOutputVar);

        repl := addInputReplacements(allInputs,scalarExp,BackendVarTransform.emptyReplacements(),funcsIn,recursionLimit);

        // go through all algorithms and replace the variables with constants if possible, extend the ht after each algorithm, consider bindings of protected vars as well
        (_,_,repl) := List.mapFold2(protectVars,function evaluateFunctions_updateAlgElements(recursionLimit = recursionLimit-1),funcsIn,repl);
        (algs,_,repl) := List.mapFold2(algs,function evaluateFunctions_updateAlgElements(recursionLimit = recursionLimit-1),funcsIn,repl);
        false := hasSideEffects(List.mapFlat(algs,DAEUtil.getStatement));

        expOut := match allOutputs
          local
            DAE.Element output_var;

          // The members of a record.
          case {output_var} guard isRecordCref(DAEUtil.varCref(output_var))
            algorithm
              // The members of several records can't be told apart.
              false := Types.isArray(Expression.typeof(outputVarExp(output_var)));
              outputs := list(getConstantValue(Expression.crefExp(cr),repl) for cr in getScalarsForComplexVar(output_var));
            then if List.all(outputs,isSome) and not listEmpty(outputs) then DAE.TUPLE(list(Util.getOption(o) for o in outputs)) else expIn;

          else
            algorithm
              outputs := list(getConstantValue(outputVarExp(o),repl) for o in allOutputs);
            then if not List.all(outputs,isSome) or listEmpty(outputs) then expIn
                 elseif List.hasOneElement(outputs) then Util.getOption(listHead(outputs))
                 else DAE.TUPLE(list(Util.getOption(o) for o in outputs));
        end match;
      end if;

      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
       print("\nevaluated to: "+ExpressionBasics.printExpStr(expOut)+"\n\n");
      end if;

      then expOut;

  case DAE.ASUB(DAE.CALL(path=path, expLst=exps, attr=attr1),sub)
    algorithm
      //this ASUB stuff occurs in the flattened DAE, check this special case because of removeSimpleEquations
     exp := evaluateConstantFunctionCallExp(DAE.CALL(path=path, expLst=exps, attr=attr1), funcsIn, evalConstArgsOnly, recursionLimit);
     (exp,_) := ExpressionSimplify.simplify(DAE.ASUB(exp,sub));
     if not Expression.isConst(exp) then exp := expIn; end if;
    then exp;

  else
  // could not evaluate it
   algorithm
    then expIn;
  end matchcontinue;
end evaluateConstantFunctionCallExp;

protected function outputVarExp
  input DAE.Element var;
  output DAE.Exp exp = Expression.crefExp(DAEUtil.varCref(var));
end outputVarExp;

protected function getConstantValue
  input DAE.Exp exp;
  input BackendVarTransform.VariableReplacements repl;
  output Option<DAE.Exp> value;
protected
  DAE.Exp e;
algorithm
  (e, _) := BackendVarTransform.replaceExp(exp, repl, NONE());
  e := ExpressionSimplify.simplify(e);
  value := if Expression.isConst(e) then SOME(e) else NONE();
end getConstantValue;

protected function addInputReplacements
  "Adds the constant scalars of the arguments of a call."
  input list<DAE.Element> inputs;
  input list<list<DAE.Exp>> args "The scalars of each argument.";
  input output BackendVarTransform.VariableReplacements repl;
  input AvlTreePathFunction.Tree funcs;
  input Integer recursionLimit;
protected
  list<list<DAE.Exp>> rest = args;
  list<DAE.Exp> exps;
  list<DAE.ComponentRef> crefs;
algorithm
  for i in inputs loop
    exps :: rest := rest;
    crefs := expandComplexElementsToCrefs(i);

    if listLength(crefs) == listLength(exps) then
      exps := list(evaluateConstantCalls(e, funcs, recursionLimit) for e in exps);
      (exps, crefs) := List.filterOnTrueSync(exps, function isEvaluated(funcs = funcs), crefs);
      repl := BackendVarTransform.addReplacements(repl, crefs, exps, NONE());
    end if;
  end for;
end addInputReplacements;

protected function isEvaluated
  "Returns true for a constant without calls, except for record constructors.
   Replacing a variable by a call copies the call to each use of the variable,
   and the expressions grow exponentially."
  input DAE.Exp exp;
  input AvlTreePathFunction.Tree funcs;
  output Boolean b = Expression.isConst(exp);
algorithm
  if b then
    (_, b) := Expression.traverseExpTopDown(exp, function isEvaluatedTraverser(funcs = funcs), true);
  end if;
end isEvaluated;

protected function isEvaluatedTraverser
  input output DAE.Exp exp;
  input AvlTreePathFunction.Tree funcs;
  output Boolean cont;
  input output Boolean b;
algorithm
  b := match exp
    case DAE.CALL() then b and Expression.isRecordCall(exp, funcs);
    else b;
  end match;
  cont := b;
end isEvaluatedTraverser;

protected function evaluateConstantCalls
  "Evaluates the calls in a constant expression."
  input output DAE.Exp exp;
  input AvlTreePathFunction.Tree funcs;
  input Integer recursionLimit;
algorithm
  if Expression.isConst(exp) and not isEvaluated(exp, funcs) then
    exp := ExpressionSimplify.simplify(evaluateNestedCalls(exp, funcs, recursionLimit));
  end if;
end evaluateConstantCalls;

protected function hasUnknownType" true if one of the crefs in the exp is of unknown type.
author: vwaurich 2016-11"
  input DAE.Exp eIn;
  output Boolean bOut;
algorithm
  bOut := match eIn
    local
      DAE.Type ty;
      list<DAE.Exp> eLst;
  case DAE.TUPLE(PR = eLst)
    algorithm
      then List.any(eLst,hasUnknownType);
  case DAE.CREF(ty=DAE.T_UNKNOWN())
    then true;
  else
    then false;
  end match;
end hasUnknownType;

protected function hasMultipleArrayDimensions
"outputs true if the expression type is an array with multiple dimensions."
  input DAE.Exp eIn;
  output Boolean bOut;
algorithm
  bOut := match eIn
  local
    Boolean b;
    DAE.Type ty;
    list<DAE.Exp> eLst;
  case DAE.TUPLE(PR = eLst)
    algorithm
      then List.any(eLst,hasMultipleArrayDimensions);
  case DAE.CREF(ty=ty)
    algorithm
    if Types.isArray(ty) then
      b := intNe(1, listLength(Types.getDimensionSizes(ty)));
    else
      b := false;
    end if;
    then b;
  else
    then false;
  end match;
end hasMultipleArrayDimensions;

protected function doNotInline
"outputs true if the function should not be inlined."
  input DAE.Function func;
  output Boolean dontInline;
algorithm
  dontInline := match func
 case DAE.FUNCTION(inlineType=DAE.NO_INLINE())
  then true;
 else
  then false;
  end match;
end doNotInline;


public function evaluateConstantFunction "Analyses if the rhsExp is a function call. the constant inputs are inserted and it will be checked if the outputs can be evaluated to a constant.
If the function can be completely evaluated, the function call will be removed.
If its partially constant, the constant assignments are added as additional equations and the former function will be replaced with an updated new one.
author: Waurich TUD 2014-04"
  input DAE.Exp rhsExpIn;
  input DAE.Exp lhsExpIn;
  input AvlTreePathFunction.Tree funcsIn;
  input list<CallSignature> callSignLstIn;
  input Integer recursionLimit;
  output DAE.Exp rhsExpOut;
  output DAE.Exp lhsExpOut;
  output list<BackendDAE.Equation> addedEquations;
  output AvlTreePathFunction.Tree funcsOut;
  output Boolean changed;
  output list<CallSignature> callSignLstOut;
protected
  Boolean funcIsConst, hasAssert, isUnknownType, isNDimArray;
  Absyn.Path path;
  BackendVarTransform.VariableReplacements repl;
  DAE.CallAttributes attr1;
  DAE.Exp exp, outputExp;
  DAE.Function func;
  AvlTreePathFunction.Tree funcs;
  list<BackendDAE.Equation> constEqs;
  list<DAE.Statement> copyStmts;
  list<DAE.Element> elements, algs, allInputs, protectVars, allOutputs, newOutputVars, localOutputs;
  list<DAE.Exp> exps, expsIn, outputExps, constLhs, constRhs, varLhs;
  list<DAE.Subscript> sub;
  list<list<DAE.Exp>> scalarExp;
  CallSignature signature;
  list<CallSignature> callSignLst;
  Boolean continueEval;
algorithm
  // The recursion limit decreases when calling functions recursively.
  // Fail when it reaches 0 to try and avoid stack overflows due to infinite recursion.
  true := recursionLimit > 0;

  (rhsExpOut, lhsExpOut, addedEquations, funcsOut, changed, callSignLstOut) :=
      matchcontinue(rhsExpIn, callSignLstIn)
    case(DAE.CALL(path=path, expLst=expsIn, attr=attr1), callSignLst)
      algorithm

        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("\nStart function evaluation of:\n"+ExpressionBasics.printExpStr(lhsExpIn)+" := "+ExpressionBasics.printExpStr(rhsExpIn)+"\n\n");
        end if;

        //------------------------------------------------
        //Check if this particular call signature has been analysed before
        //------------------------------------------------
          //print(stringDelimitList(List.map(callSignLst,callSignatureStr),"\n"));
        continueEval := checkCallSignatureForExp(rhsExpIn,callSignLst);
        isUnknownType := hasUnknownType(lhsExpIn);
        isNDimArray := hasMultipleArrayDimensions(lhsExpIn);

        if not continueEval and Flags.isSet(Flags.EVAL_FUNC_DUMP) then print("THIS FUNCTION CALL WITH THIS SPECIFIC SIGNATURE CANNOT BE EVALUTED\n"); end if;
        if not continueEval or isUnknownType or isNDimArray then fail(); end if;

        //------------------------------------------------
        //Collect all I/O Information for the function call
        //------------------------------------------------

        // get the elements of the function and the algorithms
        SOME(func) := AvlTreePathFunction.get(funcsIn,path);

        false := doNotInline(func);

        elements := DAEUtil.getFunctionElements(func);
        protectVars := List.filterOnTrue(elements,DAEUtil.isProtectedVar);
        algs := List.filterOnTrue(elements,DAEUtil.isAlgorithm);
        //algs = listAppend(protectVars,algs);
        //print("elements: "+DAEDump.dumpElementsStr(elements)+"\n");

        // some exceptions
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) and listEmpty(elements) then
          print("Its a Record!\n");
          false:=true;
        elseif Flags.isSet(Flags.EVAL_FUNC_DUMP) and (listEmpty(protectVars) and listEmpty(algs)) then
          print("Its a Built-In!\n");
          false:=true;
        end if;

        false := listEmpty(elements);  // its a record
        false := listEmpty(algs); // its a built in function

        // get the input exps from the call
        exps := list(evaluateConstantFunctionCallExp(e, funcsIn, false, recursionLimit-1) for e in expsIn);
        scalarExp := List.map1(exps,expandComplexExpressions,funcsIn);//these exps are evaluated as well
        allInputs := List.filterOnTrue(elements,DAEUtil.isInputVar);

        // get all output crefs (complex and scalar)
        allOutputs := List.filterOnTrue(elements,DAEUtil.isOutputVar);
        outputExps := if List.hasOneElement(allOutputs) then {lhsExpIn} else DAEUtil.getTupleExps(lhsExpIn);
        true := listLength(outputExps) == listLength(allOutputs);

        //------------------------------------------------
        //evaluate function call
        //------------------------------------------------

        //build replacement rules
        repl := addInputReplacements(allInputs,scalarExp,BackendVarTransform.emptyReplacements(),funcsIn,recursionLimit);

        // go through all algorithms and replace the variables with constants if possible, extend the ht after each algorithm
        (algs,funcs,repl) := List.mapFold2(algs,function evaluateFunctions_updateAlgElements(recursionLimit = recursionLimit-1),funcsIn,repl);
          //print("\nall algs after"+intString(listLength(algs))+"\n"+DAEDump.dumpElementsStr(algs)+"\n");
          //BackendVarTransform.dumpReplacements(repl);

        hasAssert := hasSideEffects(List.mapFlat(algs,DAEUtil.getStatement));
        (constLhs,constRhs,varLhs,newOutputVars,localOutputs,copyStmts) := splitOutputs(allOutputs,outputExps,funcs,repl);
        funcIsConst := listEmpty(varLhs);

        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          if listEmpty(constLhs) then
            print("the function output is not constant in any case\n");
          elseif funcIsConst and hasAssert then
            print("the function output is completely constant but there is an assertion\n");
          elseif funcIsConst then
            print("the function output is completely constant\n");
          end if;
        end if;

        false := listEmpty(constLhs) or funcIsConst and hasAssert;

        signature := getCallSignatureForCall(rhsExpIn);
        signature.canBeEvaluated := true;
        callSignLst := signature::callSignLst;

        if funcIsConst then
          outputExp :: constLhs := constLhs;
          exp :: constRhs := constRhs;
        else
          // The new function only calculates the variable parts.
          algs := {DAE.ALGORITHM(DAE.ALGORITHM_STMTS(listAppend(List.mapFlat(algs,DAEUtil.getStatement),copyStmts)),DAE.emptyElementSource)};
          elements := List.flatten({allInputs,newOutputVars,localOutputs,protectVars,algs});
          (path,funcs) := addEvaluatedFunction(func,elements,newOutputVars,allOutputs,funcs);

          outputExp := if List.hasOneElement(varLhs) then listHead(varLhs) else DAE.TUPLE(varLhs);
          attr1.ty := getResultType(newOutputVars);
          attr1.tuple_ := Types.isTuple(attr1.ty);
          exp := DAE.CALL(path,expsIn,attr1);
        end if;

        constEqs := list(BackendEquation.generateEquation(l,r,DAE.emptyElementSource,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)
          threaded for l in constLhs, r in constRhs);
        outputExp := setRecordTypes(outputExp);

        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("Finish evaluation of:\n"+ExpressionBasics.printExpStr(lhsExpIn)+" := "+ExpressionBasics.printExpStr(rhsExpIn)+"\nto:\n"+ExpressionBasics.printExpStr(outputExp)+" := "+ExpressionBasics.printExpStr(exp)+"\n");
          if not listEmpty(constEqs) then
            BackendDump.dumpEquationList(constEqs,"including the additional equations:\n");
          end if;
        end if;
      then
        (exp,outputExp,constEqs,funcs,true,callSignLst);

  case(DAE.ASUB(DAE.CALL(path=path, expLst=exps, attr=attr1),sub), callSignLst)
    algorithm
      exp := DAE.CALL(path=path, expLst=exps, attr=attr1);

      //Check if this particular call signature has been analysed before
      continueEval := checkCallSignatureForExp(exp,callSignLst);
      if not continueEval and Flags.isSet(Flags.EVAL_FUNC_DUMP) then print("THIS FUNCTION CALL WITH THIS SPECIFIC SIGNATURE CANNOT BE EVALUTED\n"); end if;
      if not continueEval then fail(); end if;

      //this ASUB stuff occurs in the flattened DAE, check this special case because of removeSimpleEquations
      exp := evaluateConstantFunctionCallExp(exp,funcsIn, false, recursionLimit);
      (exp,_) := ExpressionSimplify.simplify(DAE.ASUB(exp,sub));

      changed := true;
      if not Expression.isConst(exp) then
        exp := rhsExpIn;
        changed:=false;
      end if;
    then (exp,lhsExpIn,{},funcsIn,changed,callSignLst);

    else
      algorithm
        callSignLst := callSignLstIn;
        if Expression.isCall(rhsExpIn) then
          //Add a call signature for the call that could not been evaluated
          signature := getCallSignatureForCall(rhsExpIn);
          signature.canBeEvaluated := false;
          if not List.isMemberOnTrue(signature,callSignLstIn,callSignatureIsEqual) then
            callSignLst := signature::callSignLst;
          end if;
        end if;
      then (rhsExpIn,lhsExpIn,{},funcsIn,false,callSignLst);
  end matchcontinue;
end evaluateConstantFunction;

protected function expandComplexExpressions "gets the complex contents or if its not complex, then the exp itself, if its a call, get the scalar outputs.
it would be possible to evaluate the exp before.
author:Waurich TUD 2014-05"
  input DAE.Exp e;
  input AvlTreePathFunction.Tree funcs;
  output list<DAE.Exp> eLst;
algorithm
  eLst := matchcontinue e
    local
      Absyn.Path path;
      DAE.Function func;
      list<DAE.Exp> lst;
      list<DAE.Element> elements, allOutputs;
    case DAE.CALL(path=path, expLst=lst)
      algorithm
        SOME(func) := AvlTreePathFunction.get(funcs,path);
        elements := DAEUtil.getFunctionElements(func);
        if listEmpty(elements) then
        // its a record
          //eLst = lst;
        else
       // its a call, get the scalar outputs
        SOME(func) := AvlTreePathFunction.get(funcs,path);
        elements := DAEUtil.getFunctionElements(func);
        allOutputs := List.filterOnTrue(elements,DAEUtil.isOutputVar);
        lst := List.map(List.flatten(List.map(allOutputs,getScalarsForComplexVar)),Expression.crefExp);
        end if;
      then
        lst;
    case _
      algorithm
        lst := Expression.getComplexContents(e);
        false := listEmpty(lst);
      then
        lst;
    else
      algorithm
        //print("Could not scalarize EXP:\n");
        //print(ExpressionDump.dumpExpStr(e,0)+"\n");
      then {e};
  end matchcontinue;
end expandComplexExpressions;

protected function splitOutputs
  "Separates the constant parts of the outputs from the parts that must still
   be calculated. An output that is only partly constant is split into scalars."
  input list<DAE.Element> outputs;
  input list<DAE.Exp> lhs "What each output is assigned to.";
  input AvlTreePathFunction.Tree funcTree;
  input BackendVarTransform.VariableReplacements repl;
  output list<DAE.Exp> constLhs = {};
  output list<DAE.Exp> constRhs = {};
  output list<DAE.Exp> varLhs = {};
  output list<DAE.Element> varOutputs = {};
  output list<DAE.Element> localOutputs = {} "Outputs that only the algorithm still uses.";
  output list<DAE.Statement> copyStmts = {} "Copies the scalars to the new outputs.";
protected
  list<DAE.Exp> rest = lhs, scalar_lhs;
  DAE.Exp exp, e;
  DAE.Element var;
  DAE.Statement stmt;
  list<DAE.ComponentRef> scalars;
  Option<DAE.Exp> value;
  list<Option<DAE.Exp>> values;
  Boolean split;
algorithm
  for o in outputs loop
    exp :: rest := rest;
    value := if isRecordCref(DAEUtil.varCref(o)) then NONE() else getConstantValue(outputVarExp(o), repl);

    if Expression.isWild(exp) then
      localOutputs := makeLocal(o) :: localOutputs;
    elseif isSome(value) then
      constLhs := exp :: constLhs;
      constRhs := Util.getOption(value) :: constRhs;
      localOutputs := makeLocal(o) :: localOutputs;
    else
      scalars := getScalarsForComplexVar(o);
      values := list(getConstantValue(Expression.crefExp(cr), repl) for cr in scalars);
      scalar_lhs := getScalarExps(exp, funcTree);

      // The backend can't solve an equation for a record with only one member.
      split := List.any(values, isSome) or List.hasOneElement(scalars) and isRecordCref(DAEUtil.varCref(o));

      if split and listLength(scalar_lhs) == listLength(scalars) and List.all(scalar_lhs, Expression.isCref) then
        for cr in scalars loop
          e :: scalar_lhs := scalar_lhs;
          value :: values := values;

          if isSome(value) then
            constLhs := e :: constLhs;
            constRhs := Util.getOption(value) :: constRhs;
          else
            (var, stmt) := generateScalarOutputElement(cr, o);
            varLhs := e :: varLhs;
            varOutputs := var :: varOutputs;
            copyStmts := stmt :: copyStmts;
          end if;
        end for;

        localOutputs := makeLocal(o) :: localOutputs;
      else
        varLhs := exp :: varLhs;
        varOutputs := o :: varOutputs;
      end if;
    end if;
  end for;

  constLhs := listReverse(constLhs);
  constRhs := listReverse(constRhs);
  varLhs := listReverse(varLhs);
  varOutputs := listReverse(varOutputs);
  localOutputs := listReverse(localOutputs);
  copyStmts := listReverse(copyStmts);
end splitOutputs;

protected function makeLocal
  input output DAE.Element var;
algorithm
  var := DAEUtil.setElementVarVisibility(var, DAE.PROTECTED());
  var := DAEUtil.setElementVarDirection(var, DAE.BIDIR());
end makeLocal;

protected function expandComplexElementsToCrefs "gets the complex contents or if its not complex, then the element itself and converts them to crefs.
author:Waurich TUD 2014-05"
  input DAE.Element e;
  output list<DAE.ComponentRef> eLst;
algorithm
  eLst := if isNotComplexVar(e) then {DAEUtil.varCref(e)} else getScalarsForComplexVar(e);
end expandComplexElementsToCrefs;

protected function hasSideEffects
  "Returns true if one of the statements can stop the simulation or calls a
   function without using its result."
  input list<DAE.Statement> stmts;
  output Boolean b = List.any(stmts, hasSideEffect);
end hasSideEffects;

protected function hasSideEffect
  input DAE.Statement stmt;
  output Boolean b;
algorithm
  b := match stmt
    case DAE.STMT_ASSERT() then true;
    case DAE.STMT_TERMINATE() then true;
    case DAE.STMT_NORETCALL() then true;
    case DAE.STMT_IF() then hasSideEffects(stmt.statementLst) or
      List.any(getDAEelseStatemntLsts(stmt.else_, {}), hasSideEffects);
    case DAE.STMT_FOR() then hasSideEffects(stmt.statementLst);
    case DAE.STMT_WHILE() then hasSideEffects(stmt.statementLst);
    else false;
  end match;
end hasSideEffect;

protected function setRecordTypes "This is somehow a hack for FourBitBinaryAdder because there are function calls in the daelow on the lhs of a function call and this leads to an error in simcode creation
they are used a s a cast for record types, but they should be a cast instead of a call, aren't they?
 func1(x) = func2(y).
 this function removes the call and sets the type
 author:Waurich TUD 2014-04"
  input DAE.Exp inExp;
  output DAE.Exp outExp;
algorithm
  outExp := matchcontinue inExp
    local
      DAE.CallAttributes attr;
      DAE.ComponentRef cref;
      DAE.Exp exp1;
      list<DAE.Exp> expLst;
      DAE.Type ty;
    case DAE.CALL(expLst=expLst,attr=DAE.CALL_ATTR(ty=ty))
      algorithm
        true := Expression.isCall(inExp);
        true := listLength(expLst) == 1;
        exp1 := listHead(expLst);
        cref := Expression.expCref(exp1);
        exp1 := Expression.makeCrefExp(cref,ty);
      then exp1;
    case DAE.TUPLE(PR=expLst)
      algorithm
        expLst := List.map(expLst,setRecordTypes);
      then DAE.TUPLE(expLst);
    else
    algorithm
      then inExp;
  end matchcontinue;
end setRecordTypes;

protected function generateScalarOutputElement
  "Makes a scalar output for a part of a complex output and the statement copying it out."
  input DAE.ComponentRef cref;
  input DAE.Element output_;
  output DAE.Element newOutput;
  output DAE.Statement copyStmt;
protected
  DAE.Type ty;
  DAE.ComponentRef newCref;
algorithm
  ty := ComponentReference.crefTypeFull(cref);
  newCref := ComponentReferenceBasics.makeCrefIdent(flattenCrefIdent(cref),ty,{});
  newOutput := match output_
    local
      DAE.Element var;
    case var as DAE.VAR()
      algorithm
        var.componentRef := newCref;
        var.ty := ty;
        var.dims := {};
        var.binding := NONE();
        var.direction := DAE.OUTPUT();
        var.protection := DAE.PUBLIC();
      then var;
  end match;
  copyStmt := DAE.STMT_ASSIGN(ty,Expression.crefToExp(newCref),Expression.crefToExp(cref),DAE.emptyElementSource);
end generateScalarOutputElement;

protected function flattenCrefIdent
  "o.i.b[2] -> o_i_b_2"
  input DAE.ComponentRef cref;
  output String ident;
algorithm
  ident := match cref
    local
      DAE.ComponentRef rest;
      DAE.Ident id;
      list<DAE.Subscript> subs;
    case DAE.CREF_QUAL(ident=id,subscriptLst=subs,componentRef=rest)
      then id + flattenSubscripts(subs) + "_" + flattenCrefIdent(rest);
    case DAE.CREF_IDENT(ident=id,subscriptLst=subs)
      then id + flattenSubscripts(subs);
  end match;
end flattenCrefIdent;

protected function flattenSubscripts
  input list<DAE.Subscript> subs;
  output String str = "";
algorithm
  for sub in subs loop
    str := str + "_" + ExpressionDump.subscriptString(sub);
  end for;
end flattenSubscripts;

protected function addEvaluatedFunction
  "Adds a function with a new body and a new name. Calls with the same constant
   arguments share one function."
  input DAE.Function func;
  input list<DAE.Element> body;
  input list<DAE.Element> outputs;
  input list<DAE.Element> origOutputs;
  output Absyn.Path path = DAEUtil.functionName(func);
  input output AvlTreePathFunction.Tree funcs;
protected
  constant Integer MAX_COMPARED = 8 "Limits the time if all calls have different constants.";
  DAE.Function new_func = func;
  Absyn.Path orig_path = path;
  Option<DAE.Function> old_func;
algorithm
  for i in 1:MAX_COMPARED loop
    path := evaluatedFunctionPath(orig_path, i);

    if not AvlTreePathFunction.hasKey(funcs, path) then
      break;
    end if;

    old_func := AvlTreePathFunction.get(funcs, path);

    if isSome(old_func) and valueEq(DAEUtil.getFunctionElements(Util.getOption(old_func)), body) then
      return;
    end if;
  end for;

  if AvlTreePathFunction.hasKey(funcs, path) then
    path := evaluatedFunctionPath(orig_path, getUnusedIndex(orig_path, MAX_COMPARED, funcs));
  end if;

  () := match new_func
    case DAE.FUNCTION()
      algorithm
        new_func.path := path;
        new_func.type_ := updateFunctionType(new_func.type_, outputs, origOutputs);
        new_func.functions := {DAE.FUNCTION_DEF(body)};
        new_func.sideEffects := Pointer.create(DAE.SideEffects.UNKNOWN);
      then
        ();
  end match;

  funcs := AvlTreePathFunction.addDaeFunction({new_func}, funcs);
end addEvaluatedFunction;

protected function evaluatedFunctionPath
  input Absyn.Path origPath;
  input Integer index;
  output Absyn.Path path;
algorithm
  path := AbsynUtil.pathSetLastIdent(AbsynUtil.makeNotFullyQualified(origPath),
    AbsynUtil.pathLastIdent(origPath) + "_eval" + intString(index));
end evaluatedFunctionPath;

protected function getUnusedIndex
  "Finds an unused index for the name of an evaluated function by bisection."
  input Absyn.Path origPath;
  input Integer usedIndex;
  input AvlTreePathFunction.Tree funcs;
  output Integer index = 2 * usedIndex;
protected
  Integer used = usedIndex, middle;
algorithm
  while AvlTreePathFunction.hasKey(funcs, evaluatedFunctionPath(origPath, index)) loop
    used := index;
    index := 2 * index;
  end while;

  while index - used > 1 loop
    middle := intDiv(used + index, 2);

    if AvlTreePathFunction.hasKey(funcs, evaluatedFunctionPath(origPath, middle)) then
      used := middle;
    else
      index := middle;
    end if;
  end while;
end getUnusedIndex;

protected function getResultType
  input list<DAE.Element> outputs;
  output DAE.Type ty;
protected
  list<DAE.Type> types;
algorithm
  types := list(Expression.typeof(outputVarExp(o)) for o in outputs);
  ty := if List.hasOneElement(types) then listHead(types) else DAE.T_TUPLE(types, SOME(list(DAEUtil.varName(o) for o in outputs)));
end getResultType;

protected function updateFunctionType "sets the resultTypes in the functionType
author:Waurich TUD 2014-05"
  input DAE.Type typIn;
  input list<DAE.Element> outputs;  // the new outputs of the function
  input list<DAE.Element> originOutputs; // the original outputs of the function
  output DAE.Type typOut;
algorithm
  typOut := matchcontinue typIn
    local
      DAE.Type ty;
  case ty as DAE.T_FUNCTION()
    algorithm
      //print("the out types1: "+TypesDump.unparseType(outType)+"\n");
      ty.funcResultType := getResultType(outputs);
      //print("the out types2: "+TypesDump.unparseType(outType)+"\n");
    then ty;
  else
    then typIn;
  end matchcontinue;
end updateFunctionType;

protected function assignReplacement
  "Updates the replacements for cref := exp. Removes the old value of
   everything that overlaps with cref, and adds the constant parts of exp."
  input DAE.ComponentRef cref;
  input DAE.Exp exp;
  input AvlTreePathFunction.Tree funcTree;
  input output BackendVarTransform.VariableReplacements repl;
protected
  DAE.ComponentRef cr;
  list<DAE.ComponentRef> scalars;
  list<DAE.Exp> exps;
  DAE.Exp e;
algorithm
  cr := BackendVarTransform.replaceSubscripts(cref, repl);
  BackendVarTransform.removeOverlappingReplacements(repl, cr);

  if not hasConstantSubscripts(cr) then
    return;
  end if;

  if isEvaluated(exp, funcTree) and not isRecordCref(cr) then
    repl := BackendVarTransform.addReplacement(repl, cr, exp, NONE());
  end if;

  scalars := getRecordScalars(cr);
  exps := getScalarExps(exp, funcTree);

  if listLength(scalars) == listLength(exps) then
    for scalar in scalars loop
      e :: exps := exps;

      if isEvaluated(e, funcTree) then
        repl := BackendVarTransform.addReplacement(repl, scalar, e, NONE());
      end if;
    end for;
  end if;
end assignReplacement;

protected function assignReplacements
  "Updates the replacements for a list of assignment statements."
  input list<DAE.Statement> stmts;
  input AvlTreePathFunction.Tree funcTree;
  input output BackendVarTransform.VariableReplacements repl;
protected
  DAE.Exp lhs, rhs;
algorithm
  for stmt in stmts loop
    (lhs, rhs) := match stmt
      case DAE.STMT_ASSIGN() then (stmt.exp1, stmt.exp);
      case DAE.STMT_ASSIGN_ARR() then (stmt.lhs, stmt.exp);
    end match;

    repl := assignReplacement(Expression.expCref(lhs), rhs, funcTree, repl);
  end for;
end assignReplacements;

protected function removeAssigned
  "Removes the replacements of everything that can have been assigned."
  input list<DAE.ComponentRef> crefs;
  input BackendVarTransform.VariableReplacements repl;
algorithm
  for cref in crefs loop
    BackendVarTransform.removeOverlappingReplacements(repl, cref);
  end for;
end removeAssigned;

protected function hasConstantSubscripts
  input DAE.ComponentRef cref;
  output Boolean b;
algorithm
  b := match cref
    case DAE.CREF_QUAL()
      then Expression.subscriptConstants(cref.subscriptLst) and hasConstantSubscripts(cref.componentRef);
    case DAE.CREF_IDENT() then Expression.subscriptConstants(cref.subscriptLst);
    else false;
  end match;
end hasConstantSubscripts;

protected function isRecordCref
  "Returns true for a record and for an array of records."
  input DAE.ComponentRef cref;
  output Boolean b = Expression.isRecordType(Types.arrayElementType(ComponentReference.crefLastType(cref)));
end isRecordCref;

protected function hasConstantPart
  input DAE.ComponentRef cref;
  input BackendVarTransform.VariableReplacements repl;
  output Boolean b;
protected
  DAE.ComponentRef cr = BackendVarTransform.replaceSubscripts(cref, repl);
algorithm
  b := BackendVarTransform.hasReplacement(repl, cr) or
       List.any(getRecordScalars(cr), function BackendVarTransform.hasReplacement(repl = repl));
end hasConstantPart;

protected function getScalarExps
  "Returns the scalars of an array or a record in the order of
   getRecordScalars, or an empty list if they are not known."
  input DAE.Exp exp;
  input AvlTreePathFunction.Tree funcTree;
  output list<DAE.Exp> exps;
algorithm
  try
    exps := getScalarExps2(exp, funcTree);
  else
    exps := {};
  end try;
end getScalarExps;

protected function getScalarExps2
  input DAE.Exp exp;
  input AvlTreePathFunction.Tree funcTree;
  output list<DAE.Exp> exps;
algorithm
  exps := match exp
    case DAE.ARRAY() then List.flatten(list(getScalarExps2(e, funcTree) for e in exp.array));
    case DAE.MATRIX() then List.flatten(exp.matrix);
    case DAE.RECORD() then List.flatten(list(getScalarExps2(e, funcTree) for e in exp.exps));

    case DAE.CALL() guard Expression.isRecordCall(exp, funcTree)
      then List.flatten(list(getScalarExps2(e, funcTree) for e in exp.expLst));

    case DAE.CREF() guard isCompositeType(exp.ty)
      then list(Expression.crefExp(cr) for cr in ComponentReference.expandCref(exp.componentRef, true));

    else
      algorithm
        false := isCompositeType(Expression.typeof(exp));
      then
        {exp};
  end match;
end getScalarExps2;

protected function isCompositeType
  input DAE.Type ty;
  output Boolean b = Types.isArray(ty) or Expression.isRecordType(ty);
end isCompositeType;

protected function evaluateFunctions_updateAlgElements "gets the statements from an algorithm in order to traverse them and tries to evaluate the binding expressions from protected vars.
author:Waurich TUD 2014-03"
  input output DAE.Element element;
  input output AvlTreePathFunction.Tree funcTree;
  input output BackendVarTransform.VariableReplacements repl;
  input Integer recursionLimit;
algorithm
  element := match element
    local
      DAE.Algorithm alg;
      DAE.ElementSource source;
      DAE.Exp exp;
      DAE.ComponentRef cref;
      list<DAE.Statement> stmts;
      list<DAE.Exp> scalarExps;
      list<DAE.ComponentRef> scalars;
  case DAE.ALGORITHM(alg,source)
    algorithm
      stmts := DAEUtil.getStatement(element);
      (stmts,funcTree,repl) := evaluateFunctions_updateStatement(stmts,funcTree,repl,{},recursionLimit);
      alg := DAE.ALGORITHM_STMTS(stmts);
    then DAE.ALGORITHM(alg,source);

  case DAE.VAR(componentRef=cref,binding=SOME(exp))
    algorithm
      (exp,_) := BackendVarTransform.replaceExp(exp, repl,NONE());
      (exp,_) := ExpressionSimplify.simplify(exp);
      exp := evaluateConstantCalls(exp, funcTree, recursionLimit);
      if isEvaluated(exp, funcTree) then
        //add replacement for complex and scalar values
        repl := BackendVarTransform.addReplacement(repl,cref,exp,NONE());
        scalars := ComponentReference.expandCref(cref,false);
        scalarExps := Expression.getComplexContents(exp);
        if listLength(scalars)==listLength(scalarExps) then
          repl := BackendVarTransform.addReplacements(repl,scalars,scalarExps,NONE());
        end if;
      end if;
    then (DAEUtil.replaceBindungInVar(exp,element));
  else
   then element;
  end match;
end evaluateFunctions_updateAlgElements;

protected function unboxExp
"takes an expression and unboxes it if it is boxed"
  input DAE.Exp ie;
  input Boolean bIn;
  output DAE.Exp outExp;
  output Boolean bOut;
algorithm
  (outExp, bOut) := match ie
    local
      DAE.Exp e;
    case DAE.BOX(e) then unboxExp(e,true);
    else (ie,bIn);
  end match;
end unboxExp;


protected function evaluateFunctions_updateStatement "replaces the statements with regards to the given varReplacements and check for constant assignments.
if there are constant assignments add this replacement rule
author:Waurich TUD 2014-03"
  input output list<DAE.Statement> stmts;
  input output AvlTreePathFunction.Tree funcTree;
  input output BackendVarTransform.VariableReplacements repl;
  input list<DAE.Statement> lstIn;
  input Integer recursionLimit;
protected
  list<list<DAE.Statement>> stmtsList;
algorithm
  stmtsList := list(
    match stmt
      local
        Boolean isCon, predicted, isEval;
        DAE.ElementSource source;
        DAE.Exp exp0, exp1, exp2, cond, msg, lvl;
        DAE.Else else_;
        list<BackendDAE.Equation> addEqs;
        list<DAE.ComponentRef> outputs;
        list<DAE.Statement> stmts1, stmtsIf, addStmts, stmtsNew, allStmts;
        list<DAE.Exp> expLst;

      case DAE.STMT_ASSIGN(exp1=exp1, exp=exp2, source=source)
        algorithm
          (stmts1,funcTree,repl) := evaluateAssignment(stmt,exp1,exp2,source,funcTree,repl,recursionLimit);
        then stmts1;

      case DAE.STMT_ASSIGN_ARR(lhs=exp1, exp=exp2, source=source)
        algorithm
          (stmts1,funcTree,repl) := evaluateAssignment(stmt,exp1,exp2,source,funcTree,repl,recursionLimit);
        then stmts1;

      case DAE.STMT_IF(statementLst=stmtsIf, else_=else_)
        algorithm
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("IF-statement:\n"+DAEDump.ppStatementStr(stmt));
          end if;

          //check if the conditions can be evaluated, get evaluated stmts
          (isEval,stmts1,repl) := evaluateIfStatement(stmt,FUNCINFO(repl,funcTree),recursionLimit);

          // if its not definite which case, try to predict a constant output, maybe its partially constant, then remove function outputs replacements
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) and not isEval then
            print("-->try to predict the outputs \n");
          end if;
          if not isEval then
            // Every branch is evaluated, so a speculation doubles what is used of the
            // limit; nested speculation runs out of it after a few levels.
            ((stmtsNew,addStmts),FUNCINFO(repl,funcTree)) := predictIfOutput(stmt,FUNCINFO(repl,funcTree),max(0, 2*recursionLimit - Flags.getConfigInt(Flags.EVAL_RECURSION_LIMIT) - 1));

            // Any of the branches can be the one that is executed.
            allStmts := List.flatten(stmtsIf :: getDAEelseStatemntLsts(else_,{}));
            removeAssigned(getAssignedCrefs(allStmts),repl);
            repl := assignReplacements(addStmts,funcTree,repl);

            if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
              print("could it be predicted? "+boolString(not listEmpty(addStmts))+"\n");
            end if;
          else
            stmtsNew := stmts1;
            addStmts := {};
          end if;

          stmts1 := if listEmpty(addStmts) then stmts1 else stmtsNew;

          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("evaluated IF-statements to:\n"+stringDelimitList(List.map(listAppend(stmts1,addStmts),DAEDump.ppStatementStr),"\n")+"\n\n");
          end if;
       then listAppend(stmts1, addStmts);

      case DAE.STMT_TUPLE_ASSIGN(expExpLst=expLst, exp=exp0)
        algorithm
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("Tuple-statement:\n"+DAEDump.ppStatementStr(stmt));
          end if;
          (exp1,_) := BackendVarTransform.replaceExp(exp0,repl,NONE());

          exp2 := DAE.TUPLE(expLst);
          (exp1,exp2,addEqs,funcTree) := evaluateConstantFunction(exp1,exp2,funcTree,{},recursionLimit);
          isCon := Expression.isConst(exp1) and not Expression.isCall(exp1) and not Expression.isTuple(exp2);
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("--> is the tuple const? "+boolString(isCon)+"\n");
          end if;

          // the old values of the assigned variables are not valid any more
          removeAssigned(list(BackendVarTransform.replaceSubscripts(Expression.expCref(e),repl) for e in expLst),repl);

          // build the new statements
          stmtsNew := if isCon then {makeAssignment(exp2,exp1)} else {stmt};

          stmts1 := List.map(addEqs,equationToStatement);
          repl := assignReplacements(if isCon then listAppend(stmtsNew,stmts1) else stmts1,funcTree,repl);
          stmts1 := listAppend(stmtsNew,stmts1);
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("evaluated Tuple-statements to (incl. addEqs):\n"+stringDelimitList(List.map(stmts1,DAEDump.ppStatementStr),"\n")+"\n");
          end if;
       then listReverse(stmts1);

      case DAE.STMT_FOR(statementLst=stmts1)
        algorithm
          // TODO: evaluate for-loops
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("For-statement:\n"+DAEDump.ppStatementStr(stmt));
          end if;

          // lets see if we can evaluate it
          (stmts1,funcTree,repl) := evaluateForStatement(stmt, funcTree,repl,recursionLimit);

          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("evaluated for-statements to:\n"+stringDelimitList(List.map(stmts1,DAEDump.ppStatementStr),"\n")+"\n");
          end if;
       then listReverse(stmts1);

      case DAE.STMT_WHILE(statementLst=stmts1)
        algorithm
          // TODO: evaluate while-loops
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("While-statement (not evaluated):\n"+DAEDump.ppStatementStr(stmt));
          end if;
          removeAssigned(getAssignedCrefs(stmts1),repl);
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("evaluated While-statement to:\n"+DAEDump.ppStatementStr(stmt));
          end if;
       then {stmt};

      case DAE.STMT_ASSERT(cond=cond,msg=msg,level=lvl)
        algorithm
          (cond,_) := BackendVarTransform.replaceExp(cond,repl,NONE());
          cond := evaluateConstantFunctionCallExp(cond,funcTree, false, recursionLimit);
          (cond,_) := ExpressionSimplify.simplify(cond);
          (msg,_) := BackendVarTransform.replaceExp(msg,repl,NONE());
          msg := evaluateConstantFunctionCallExp(msg,funcTree, false, recursionLimit);
          (msg,_) := ExpressionSimplify.simplify(msg);
          if ExpressionBasics.expEqual(cond,DAE.BCONST(false)) and Expression.sconstEnumNameString(lvl)=="AssertionLevel.error" then
            if Flags.isSet(Flags.EVAL_FUNC_DUMP) then print("ERROR: "+ExpressionBasics.printExpStr(msg)+"\n"); end if;
            fail();
          elseif ExpressionBasics.expEqual(cond,DAE.BCONST(false)) and Expression.sconstEnumNameString(lvl)=="AssertionLevel.warning" then
            if Flags.isSet(Flags.EVAL_FUNC_DUMP) then print("WARNING: "+ExpressionBasics.printExpStr(msg)+"\n"); end if;
            fail();
          end if;

          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("assert-statement:\n"+DAEDump.ppStatementStr(stmt));
          end if;
       then if ExpressionBasics.expEqual(cond,DAE.BCONST(true)) then {} else {stmt};

      case DAE.STMT_NORETCALL()
        algorithm
          if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
            print("noretcall-statement (not evaluated):\n"+DAEDump.ppStatementStr(stmt));
          end if;
       then {stmt};

      // A function that stops early can't be evaluated.
      else fail();

    end match
  for stmt in stmts);

  stmts := List.flatten(stmtsList);
end evaluateFunctions_updateStatement;


protected function evaluateAssignment
  "Evaluates lhs := rhs and updates the replacements."
  input DAE.Statement stmt;
  input DAE.Exp lhs;
  input DAE.Exp rhs;
  input DAE.ElementSource source;
  output list<DAE.Statement> stmts;
  input output AvlTreePathFunction.Tree funcTree;
  input output BackendVarTransform.VariableReplacements repl;
  input Integer recursionLimit;
protected
  DAE.ComponentRef cref;
  DAE.Exp exp, new_lhs;
  list<DAE.Statement> add_stmts;
algorithm
  if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
    print("assignment:\n"+DAEDump.ppStatementStr(stmt));
  end if;

  cref := BackendVarTransform.replaceSubscripts(Expression.expCref(lhs), repl);
  (exp, _) := BackendVarTransform.replaceExp(rhs, repl, NONE());
  exp := ExpressionSimplify.simplify(exp);
  (exp, new_lhs, funcTree, add_stmts) := evaluateConstantFunctionCall(exp, lhs, funcTree, recursionLimit);
  exp := ExpressionSimplify.simplify(exp);
  (exp, _) := Expression.traverseExpBottomUp(exp, unboxExp, false); // for metamodelica/meta/omc

  BackendVarTransform.removeOverlappingReplacements(repl, cref);

  if Expression.isCref(new_lhs) then
    repl := assignReplacement(Expression.expCref(new_lhs), exp, funcTree, repl);
  end if;

  stmts := if isEvaluated(exp, funcTree) and not Expression.isCall(exp) then makeAssignment(new_lhs, exp, source) :: add_stmts else {stmt};

  repl := assignReplacements(add_stmts, funcTree, repl);

  if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
    print("evaluated assignment to:\n"+stringDelimitList(List.map(stmts,DAEDump.ppStatementStr),"\n")+"\n");
  end if;
end evaluateAssignment;

protected function evaluateForStatement"evaluates a for statement. nested for loops wont work"
  input DAE.Statement stmtIn;
  input AvlTreePathFunction.Tree funcTreeIn;
  input BackendVarTransform.VariableReplacements replIn;
  input Integer recursionLimit;
  output list<DAE.Statement> stmtsOut = {stmtIn} "The loop, which is still needed if only a part of it is constant.";
  output AvlTreePathFunction.Tree funcTreeOut = funcTreeIn;
  output BackendVarTransform.VariableReplacements repl = replIn;
protected
  Integer start, stop, step;
  DAE.Ident iter;
  DAE.Exp range;
  DAE.ComponentRef iter_cref;
  Option<DAE.Exp> outer_value;
  list<DAE.ComponentRef> assigned;
  list<DAE.Statement> stmts;
algorithm
  DAE.STMT_FOR(iter=iter, range=range, statementLst=stmts) :=  stmtIn;
  assigned := getAssignedCrefs(stmts);
  iter_cref := ComponentReferenceBasics.makeCrefIdent(iter,DAE.T_INTEGER_DEFAULT,{});

  // The iterator can hide a variable with the same name.
  outer_value := if BackendVarTransform.hasReplacement(repl,iter_cref) then
    SOME(BackendVarTransform.getReplacement(repl,iter_cref)) else NONE();

  try
    (range,_) := BackendVarTransform.replaceExp(range,replIn,NONE());
    (start,stop,step) := getRangeBounds(range);
    true := intEq(step,1);
    true := intGe(stop,start);

    for i in start:stop loop
      repl := BackendVarTransform.addReplacement(repl,iter_cref,DAE.ICONST(i),NONE());
      (_,_,repl) := evaluateFunctions_updateStatement(stmts,funcTreeIn,repl,{},recursionLimit);

      // check if any variable has been evaluated. If not, skip the loop (this is necessary for testsuite/modelica/linear_systems/problem1.mos)
      if not List.any(assigned, function hasConstantPart(repl = repl)) then
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then print("For-loop evaluation is skipped, since the first loop evaluated nothing.\n"); end if;
        fail();
      end if;
    end for;
  else
    repl := replIn;
    removeAssigned(assigned,repl);
  end try;

  BackendVarTransform.removeReplacement(repl,iter_cref);

  if isSome(outer_value) then
    repl := BackendVarTransform.addReplacement(repl,iter_cref,Util.getOption(outer_value),NONE());
  end if;
end evaluateForStatement;

protected function getRangeBounds
  input DAE.Exp range;
  output Integer start;
  output Integer stop;
  output Integer step;
algorithm
  (start, stop, step) := match range
    local
      Integer i1,i2,i3;
  case DAE.RANGE(start=DAE.ICONST(i1),step=NONE(),stop=DAE.ICONST(i2))
    algorithm
    then (i1,i2,1);
  case DAE.RANGE(start=DAE.ICONST(i1),step=SOME(DAE.ICONST(i3)),stop=DAE.ICONST(i2))
    then (i1,i2,i3);
  else
  algorithm
    //print("getRangeBounds failed!"+ExpressionBasics.printExpStr(range)+"\n");
    then fail();
  end match;
end getRangeBounds;


protected function evaluateIfStatement "check if the cases are constant and if so evaluate them.
author: Waurich TUD 2014-04"
  input DAE.Statement stmtIn;
  input FuncInfo info;
  input Integer recursionLimit;
  output Boolean isEval;
  output list<DAE.Statement> stmtsOut;
  output BackendVarTransform.VariableReplacements replOut;
algorithm
  (isEval,stmtsOut,replOut) := matchcontinue(stmtIn,info)
    local
      Boolean  isIf, isCon, isElse, eval;
      BackendVarTransform.VariableReplacements repl, replIn;
      DAE.Else else_;
      DAE.Exp expIf,exp1;
      AvlTreePathFunction.Tree funcTree;
      list<DAE.Statement> stmtsIf,stmts1,stmtsElse;
    case(DAE.STMT_IF(exp=expIf, statementLst=stmtsIf, else_=else_),FUNCINFO(repl=replIn, funcTree=funcTree))
      algorithm
        //check if its the if
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("-->try to check if its the if case\n");
        end if;
        (exp1,_) := BackendVarTransform.replaceExp(expIf,replIn,NONE());
        exp1 := evaluateConstantFunctionCall(exp1,exp1,funcTree,recursionLimit);
        (exp1,_) := BackendVarTransform.replaceExp(exp1,replIn,NONE());
        (exp1,_) := ExpressionSimplify.simplify(exp1);
        isCon := Expression.isConst(exp1);
        isIf := if isCon then Expression.toBool(exp1) else false;

        // check if its the IF case, if true then evaluate:
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("-->is the if const? "+boolString(isCon)+" and is it the if case ? "+boolString(isIf)+"\n");
        end if;
        if isIf and isCon then
           (stmts1,funcTree,repl) := evaluateFunctions_updateStatement(stmtsIf,funcTree,replIn,{},recursionLimit);  // without listIn
        else
          stmts1 := {stmtIn};
          repl := replIn;
        end if;

        // if its definitly not the if, check the else
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) and not isIf then
          print("-->try to check if its another case\n");
        end if;
        if isCon and not isIf then
          (stmtsElse,isElse) := evaluateElse(else_,info,recursionLimit);
        else
          stmtsElse := {stmtIn};
          isElse := false;
        end if;
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) and not isIf then
          print("-->is it an other case? "+boolString(isElse)+"\n");
        end if;
        if isCon and isElse then
          (stmts1,funcTree,repl) := evaluateFunctions_updateStatement(stmtsElse,funcTree,replIn,{},recursionLimit);
        else
        end if;
        eval := isCon and (isIf or isElse);
     then
       (eval,stmts1,repl);
     else
       algorithm
         if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
           print("evaluateIfStatement failed \n");
         end if;
       then
         fail();
  end matchcontinue;
end evaluateIfStatement;

protected function evaluateElse "checks if its one of the elseif cases.
author: Waurich TUD 2014-04"
  input DAE.Else elseIn;
  input FuncInfo info;
  input Integer recursionLimit;
  output list<DAE.Statement> stmtsOut;
  output Boolean isElse;
algorithm
  (stmtsOut,isElse) := match(elseIn,info)
    local
      Boolean isCon,isElseIf;
      BackendVarTransform.VariableReplacements replIn;
      DAE.Exp expIf,exp1;
      DAE.Else else_;
      AvlTreePathFunction.Tree funcTree;
      list<DAE.Statement> stmts;
    case(DAE.ELSEIF(exp=expIf,statementLst=stmts,else_=else_),FUNCINFO(repl=replIn, funcTree=funcTree))
      algorithm
        // check if its the elseif
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("-->try to check if its the elseif case\n");
        end if;
        exp1 := evaluateConstantFunctionCall(expIf,expIf,funcTree,recursionLimit);
        (exp1,_) := BackendVarTransform.replaceExp(exp1,replIn,NONE());
        (exp1,_) := ExpressionSimplify.simplify(exp1);
        isCon := Expression.isConst(exp1);
        isElseIf := if isCon then Expression.toBool(exp1) else false;
        if isCon and not isElseIf then
          (stmts,isElseIf) := evaluateElse(else_,info,recursionLimit);
        end if;
      then
        (stmts,isElseIf);
    case(DAE.ELSE(statementLst=stmts),FUNCINFO())
      algorithm
        // if everything else was const and false, it has to be the else
      then
        (stmts,true);
    case(DAE.NOELSE(),FUNCINFO())
      then
        ({},true);
  end match;
end evaluateElse;

protected function equationToStatement "converts a simple BackendDAE.Equation to a DAE.Statement
author:Waurich TUD 2014-04"
  input BackendDAE.Equation eqIn;
  output DAE.Statement stmtOut;
algorithm
  stmtOut := match eqIn
    local
      DAE.ElementSource source;
      DAE.Exp rhs,lhs;
    case BackendDAE.EQUATION(exp=lhs,scalar=rhs,source=source)
      then makeAssignment(lhs,rhs,source);
    case BackendDAE.ARRAY_EQUATION(left=lhs,right=rhs,source=source)
      then makeAssignment(lhs,rhs,source);
    else
      algorithm
        print("equationToStatement failed!\n");
      then fail();
  end match;
end equationToStatement;

protected function getStatementLHS "fold function to get the lhs expressions of a statement
author:Waurich TUD 2014-04"
  input DAE.Statement stmt;
  input list<DAE.Exp> expsIn;
  output list<DAE.Exp> lhs;
algorithm
  lhs := match stmt
  local
    DAE.Else else_;
    DAE.Exp exp;
    DAE.Statement stmt1;
    list<DAE.Exp> expLst;
    list<DAE.Statement> stmtLst1,stmtLst2;
    list<list<DAE.Statement>> stmtLstLst;
  case DAE.STMT_ASSIGN(exp1=exp)
    then
      exp::expsIn;
  case DAE.STMT_TUPLE_ASSIGN(expExpLst=expLst)
    then listAppend(expLst, expsIn);
  case DAE.STMT_ASSIGN_ARR(lhs=exp)
    then exp::expsIn;
  case DAE.STMT_IF(statementLst=stmtLst1,else_=else_)
    algorithm
      stmtLstLst := getDAEelseStatemntLsts(else_,{});
      stmtLst2 := List.flatten(stmtLstLst);
      stmtLst2 := listAppend(stmtLst1,stmtLst2);
      expLst := List.fold(stmtLst2,getStatementLHS,expsIn);
    then expLst;
  case DAE.STMT_FOR(statementLst=stmtLst1)
    algorithm
      expLst := List.fold(stmtLst1,getStatementLHS,expsIn);
    then expLst;
  case DAE.STMT_PARFOR(statementLst=stmtLst1)
    algorithm
      expLst := List.fold(stmtLst1,getStatementLHS,expsIn);
    then expLst;
  case DAE.STMT_WHILE(statementLst=stmtLst1)
    algorithm
      expLst := List.fold(stmtLst1,getStatementLHS,expsIn);
    then expLst;
  case DAE.STMT_WHEN(statementLst=stmtLst1,elseWhen=SOME(stmt1))
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print(" check getStatementLHS for WHEN!\n"+DAEDump.ppStatementStr(stmt));
      end if;
      expLst := List.fold(stmtLst1,getStatementLHS,expsIn);
      expLst := getStatementLHS(stmt1,expLst);
    then expLst;
  case DAE.STMT_WHEN(statementLst=stmtLst1,elseWhen=NONE())
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print(" check getStatementLHS for WHEN!\n"+DAEDump.ppStatementStr(stmt));
      end if;
      expLst := List.fold(stmtLst1,getStatementLHS,expsIn);
    then expLst;
  case DAE.STMT_ASSERT()
    algorithm
      //bcall1(Flags.isSet(Flags.EVAL_FUNC_DUMP),print,"getStatementLHS update for ASSERT!\n"+DAEDump.ppStatementStr(stmt));
    then expsIn;
  case DAE.STMT_TERMINATE()
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print("getStatementLHS update for TERMINATE!\n"+DAEDump.ppStatementStr(stmt));
      end if;
    then fail();
  case DAE.STMT_REINIT()
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print("getStatementLHS update for REINIT!\n"+DAEDump.ppStatementStr(stmt));
      end if;
    then fail();
  case DAE.STMT_NORETCALL()
    then expsIn;
  case DAE.STMT_RETURN()
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print("getStatementLHS update for RETURN!\n"+DAEDump.ppStatementStr(stmt));
      end if;
    then fail();
  case DAE.STMT_BREAK()
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print("getStatementLHS update for BREAK!\n"+DAEDump.ppStatementStr(stmt));
      end if;
    then fail();
  case DAE.STMT_ARRAY_INIT()
    algorithm
      if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
        print("getStatementLHS update for ARRAY_INIT!\n"+DAEDump.ppStatementStr(stmt));
      end if;
    then fail();
  else
    algorithm
      print("getStatementLHS update for !\n"+DAEDump.ppStatementStr(stmt));
    then fail();
  end match;
end getStatementLHS;

protected function getAssignedCrefs
  "Returns everything that the statements can assign. Fails if they can stop
   the loop or the function early."
  input list<DAE.Statement> stmts;
  output list<DAE.ComponentRef> crefs;
algorithm
  crefs := list(Expression.expCref(e) for e in List.fold(stmts, getStatementLHS, {}));
end getAssignedCrefs;

protected function getDAEelseStatemntLsts "get all statements for every else or elseif clause
author:Waurich TUD 2014"
  input DAE.Else elseIn;
  input list<list<DAE.Statement>> stmtLstsIn;
  output list<list<DAE.Statement>> stmtLstsOut;
algorithm
  stmtLstsOut := match elseIn
    local
      DAE.Else else1;
      list<DAE.Statement> stmts;
      list<list<DAE.Statement>> stmtsLst;
    case DAE.ELSEIF(statementLst=stmts,else_=else1)
      algorithm
        stmtsLst := stmts::stmtLstsIn;
        stmtsLst := getDAEelseStatemntLsts(else1,stmtsLst);
      then
        stmtsLst;
    case DAE.ELSE(statementLst=stmts)
      algorithm
        stmtsLst := stmts::stmtLstsIn;
      then
        stmtsLst;
    else
      stmtLstsIn;
  end match;
end getDAEelseStatemntLsts;

protected function evaluateConstantFunctionCall
  input DAE.Exp exp;
  input DAE.Exp lhs;
  input AvlTreePathFunction.Tree funcs;
  input Integer recursionLimit;
  output DAE.Exp outExp;
  output DAE.Exp outLhs;
  output AvlTreePathFunction.Tree outFuncs;
  output list<DAE.Statement> addedStmts;
protected
  list<BackendDAE.Equation> eqs;
  DAE.Exp call;
algorithm
  call := match exp
    case DAE.UNBOX() then exp.exp;
    else exp;
  end match;

  if hasAlgorithm(call, funcs) then
    (outExp, outLhs, eqs, outFuncs) := evaluateConstantFunction(call, lhs, funcs, {}, recursionLimit);
    addedStmts := List.map(eqs, equationToStatement);
  else
    // The arguments are only a part of the value, so they must be completely constant.
    outExp := if Expression.isCall(call) or Expression.isConst(call) then evaluateNestedCalls(exp, funcs, recursionLimit) else exp;
    (outLhs, outFuncs, addedStmts) := (lhs, funcs, {});
  end if;
end evaluateConstantFunctionCall;

protected function evaluateNestedCalls
  input output DAE.Exp exp;
  input AvlTreePathFunction.Tree funcs;
  input Integer recursionLimit;
algorithm
  (exp, _) := Expression.traverseExpTopDown(exp, function evaluateNestedCall(funcs = funcs, recursionLimit = recursionLimit), 0);
end evaluateNestedCalls;

protected function evaluateNestedCall
  input output DAE.Exp exp;
  input AvlTreePathFunction.Tree funcs;
  input Integer recursionLimit;
  output Boolean cont "False for an evaluated call, which includes its arguments.";
  input output Integer dummy;
protected
  DAE.Exp value;
algorithm
  (exp, cont) := match exp
    case DAE.TSUB() guard hasAlgorithm(exp.exp, funcs)
      algorithm
        value := ExpressionSimplify.simplify(
          DAE.TSUB(evaluateConstantFunctionCallExp(exp.exp, funcs, false, recursionLimit), exp.ix, exp.ty));
      then
        (if Expression.isConst(value) then value else exp, false);

    case DAE.CALL() guard hasAlgorithm(exp, funcs)
      algorithm
        value := evaluateConstantFunctionCallExp(exp, funcs, false, recursionLimit);
      then
        // A tuple is only the list of the members of a record.
        (if Expression.isTuple(value) then exp else value, false);

    else (exp, true);
  end match;
end evaluateNestedCall;

protected function hasAlgorithm
  "Returns true for a call of a function that has an algorithm."
  input DAE.Exp exp;
  input AvlTreePathFunction.Tree funcs;
  output Boolean b;
algorithm
  b := match exp
    local
      DAE.Function func;

    case DAE.CALL()
      then match AvlTreePathFunction.getOpt(funcs, exp.path)
        case SOME(SOME(func)) then List.any(DAEUtil.getFunctionElements(func), DAEUtil.isAlgorithm);
        else false;
      end match;

    else false;
  end match;
end hasAlgorithm;

protected function getScalarsForComplexVar "gets the list<ComponentRef> for the scalar values of complex vars and multidimensional vars (at least real) .
author: Waurich TUD 2014-03"
  input DAE.Element inElem;
  output list<DAE.ComponentRef> crefsOut;
algorithm
  crefsOut := matchcontinue inElem
    local
      list<DAE.Dimension> dims;
      list<list<DAE.Subscript>> subslst, subslst1, subslst2;
      DAE.ComponentRef cref;
      DAE.Dimensions dimensions, dimensions2;
      DAE.Type ty;
      list<DAE.ComponentRef> crefs;
    case DAE.VAR(componentRef = cref,ty=DAE.T_COMPLEX())
      then getRecordScalars(cref);

    case DAE.VAR(componentRef=cref,ty=DAE.T_REAL(), dims=dims )
      algorithm
        subslst := expandDimension(dims,{});
        crefs := List.map1r(subslst,ComponentReference.subscriptCref,cref);
      then
        crefs;

    case DAE.VAR(componentRef=cref,ty=DAE.T_INTEGER(), dims=dims )
      algorithm
        subslst := expandDimension(dims,{});
        crefs := List.map1r(subslst,ComponentReference.subscriptCref,cref);
      then
        crefs;

    case DAE.VAR(componentRef=cref,ty=DAE.T_ARRAY(ty=DAE.T_ARRAY(ty=ty, dims=dimensions2), dims=dimensions))// a 2-dim array
      algorithm
        subslst1 := expandDimension(dimensions,{});
        subslst2 := expandDimension(dimensions2,{});
        subslst := {};
        for subs in subslst1 loop
          for subs2 in subslst2 loop
            subslst := listAppend(subs,subs2)::subslst;
          end for;
        end for;
        crefs := List.map1r(listReverse(subslst),ComponentReference.subscriptCref,cref);
      then
        crefs;

    case DAE.VAR(componentRef=cref,ty=DAE.T_ARRAY(dims=dimensions))
      algorithm
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("the array cref before\n"+stringDelimitList(List.map({cref},ComponentReferenceBasics.printComponentRefStr),"\n")+"\n");
        end if;
        crefs := ComponentReference.expandArrayCref(cref,dimensions);
      then
        if Expression.isRecordType(Types.arrayElementType(inElem.ty)) then List.flatten(List.map(crefs,getRecordScalars)) else crefs;
    case DAE.VAR(componentRef=cref,ty=DAE.T_ENUMERATION())
      algorithm
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("update getScalarsForComplexVar for enumerations: the enum cref is :"+stringDelimitList(List.map({cref},ComponentReferenceBasics.printComponentRefStr),"\n")+"\n");
        end if;
      then
        {};
    case DAE.VAR(componentRef=cref,ty=DAE.T_TUPLE())
      algorithm
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("update getScalarsForComplexVar for tuple types: the tupl cref is :\n"+stringDelimitList(List.map({cref},ComponentReferenceBasics.printComponentRefStr),"\n")+"\n");
        end if;
      then
        {};
    else
    algorithm
      then
        {};
  end matchcontinue;
end getScalarsForComplexVar;

protected function expandDimension"expands the dimensions. e.g. [3,3] {{1,1},{1,2},{1,3}, {2,1},{2,2},{2,3}, {3,1},{3,2},{3,3}}"
  input list<DAE.Dimension> dims;
  input list<list<DAE.Subscript>> subsIn;
  output list<list<DAE.Subscript>> subsOut;
algorithm
  subsOut := match dims
    local
      Integer size;
      list<Integer> range;
      DAE.Dimension dim;
      DAE.Subscript sub;
      list<DAE.Dimension> rest;
      list<DAE.Subscript> subs;
      list<list<DAE.Subscript>> subsLst, subsLst1, subFold = {};
  case dim::rest
    algorithm
      size := Expression.dimensionSize(dim);
      range := List.intRange(size);
      subs := List.map(range, Expression.intSubscript);
      subsLst := List.map(subs,List.create);
      for sub in subsIn loop
        subsLst1 := List.map1r(subsLst,listAppend,sub);
        subFold := listAppend(subFold,subsLst1) annotation(__OpenModelica_DisableListAppendWarning=true);
      end for;
      if listEmpty(subsIn) then subFold := subsLst; end if;
    then expandDimension(rest,subFold);
  case {}
    algorithm
    then subsIn;
  end match;
end expandDimension;

protected function isNotComplexVar "returns true if the given var is one dimensional (no array,record...).
author: Waurich TUD 2014-03"
  input DAE.Element inElem;
  output Boolean b;
algorithm
  b := matchcontinue inElem
    local
      list<Integer> dimints;
      list<DAE.Dimension> dims;

    case DAE.VAR(ty=DAE.T_COMPLEX(_)) then false;

    case DAE.VAR(ty=DAE.T_REAL(_), dims=dims)
      algorithm
        dimints := List.map(dims, Expression.dimensionSize);
        true := listHead(dimints) <> 0;
      then
        false;

    case DAE.VAR(ty=DAE.T_INTEGER(_), dims=dims)
      algorithm
        dimints := List.map(dims, Expression.dimensionSize);
        true := listHead(dimints) <> 0;
      then
        false;

    case DAE.VAR(ty=DAE.T_ARRAY(_)) then false;
    else true;
  end matchcontinue;
end isNotComplexVar;

public function getRecordScalars "gets all crefs from a record"
  input DAE.ComponentRef crefIn;
  output list<DAE.ComponentRef> crefsOut;
algorithm
  try
    crefsOut := ComponentReference.expandCref(crefIn, true);
  else
    crefsOut := {};
  end try;
end getRecordScalars;

// =============================================================================
// predict if statements
//
// =============================================================================

protected function evaluateFunctions_updateAllStatements "replace and update all statements and use an initial replacement for each branch
author: ptaeuber"
  input list<DAE.Statement> stmtsIn;
  input list<list<DAE.Statement>> elseStmtsLstIn;
  input BackendVarTransform.VariableReplacements replIn;
  output list<list<DAE.Statement>> stmtsLstOut = {};
  output list<BackendVarTransform.VariableReplacements> replLstOut = {} "The replacements after each branch.";
  input output AvlTreePathFunction.Tree funcTree;
  input Integer recursionLimit;
protected
  BackendVarTransform.VariableReplacements repl;
  list<DAE.Statement> stmts;
algorithm
  for branch in stmtsIn :: elseStmtsLstIn loop
    // get constant replacements as copy of replIn
    repl := getOnlyConstantReplacements(replIn);
    (stmts, funcTree, repl) := evaluateFunctions_updateStatement(branch, funcTree, repl, {}, recursionLimit);
    stmtsLstOut := stmts::stmtsLstOut;
    replLstOut := repl::replLstOut;
  end for;
  stmtsLstOut := listReverse(stmtsLstOut);
end evaluateFunctions_updateAllStatements;

protected function predictIfOutput "evaluate outputs for all if/elseif/else and check if its constant at any time
author: Waurich TUD 2014-04"
  input DAE.Statement stmtIn;
  input FuncInfo infoIn;
  input Integer recursionLimit;
  output tuple<list<DAE.Statement>,list<DAE.Statement>> stmtsOut;
  output FuncInfo infoOut;
algorithm
  (stmtsOut,infoOut) := matchcontinue(stmtIn,infoIn)
    local
      BackendVarTransform.VariableReplacements replIn;
      list<BackendVarTransform.VariableReplacements> replLst;
      DAE.Else else_;
      AvlTreePathFunction.Tree funcTree;
      Option<DAE.Exp> value;
      list<DAE.ComponentRef> crefs;
      list<DAE.Statement> stmts1,addStmts;
      list<list<DAE.Statement>> stmtsLst, elseStmtsLst;
    case(DAE.STMT_IF(statementLst=stmts1, else_=else_),FUNCINFO(replIn,funcTree))
       algorithm
         elseStmtsLst := listReverse(getDAEelseStatemntLsts(else_,{}));
         (stmtsLst, replLst, funcTree) := evaluateFunctions_updateAllStatements(stmts1, elseStmtsLst, replIn, funcTree, recursionLimit);

         // Without an else the values can stay as they are.
         if not hasElse(else_) then
           replLst := replIn :: replLst;
         end if;

         crefs := getAssignedCrefs(List.flatten(stmts1 :: elseStmtsLst));
         crefs := List.flatten(list(if isRecordCref(cr) then getRecordScalars(cr) else {cr}
           for cr guard hasConstantSubscripts(cr) in crefs));
         crefs := UnorderedSet.unique_list(crefs, ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);

         addStmts := {};
         for cr in crefs loop
           value := getCommonValue(cr, replLst);
           if isSome(value) then
             addStmts := makeAssignment(Expression.crefExp(cr), Util.getOption(value)) :: addStmts;
           end if;
         end for;

         if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
           print("--> the predicted const outputs:\n"+stringDelimitList(List.map(addStmts,DAEDump.ppStatementStr),"\n"));
         end if;
       then
         (({updateStatementsInIfStmt(stmtsLst,stmtIn)},addStmts),FUNCINFO(replIn,funcTree));
   else
       (({stmtIn},{}),infoIn);
  end matchcontinue;
end predictIfOutput;

protected function hasElse
  input DAE.Else else_;
  output Boolean b;
algorithm
  b := match else_
    case DAE.ELSE() then true;
    case DAE.ELSEIF() then hasElse(else_.else_);
    else false;
  end match;
end hasElse;

protected function getCommonValue
  "Returns the value of cref if it's the same constant in all the replacements."
  input DAE.ComponentRef cref;
  input list<BackendVarTransform.VariableReplacements> replLst;
  output Option<DAE.Exp> value = NONE();
protected
  Option<DAE.Exp> new_value;
algorithm
  for repl in replLst loop
    new_value := getConstantValue(Expression.crefExp(cref), repl);

    if isNone(new_value) or isSome(value) and
       not ExpressionBasics.expEqual(Util.getOption(new_value), Util.getOption(value)) then
      value := NONE();
      return;
    end if;

    value := new_value;
  end for;
end getCommonValue;

protected function getOnlyConstantReplacements "removes replacement rules that do not have a constant expression as value
author:Waurich TUD 2014-04"
  input BackendVarTransform.VariableReplacements replIn;
  output BackendVarTransform.VariableReplacements replOut;
protected
  list<DAE.Exp> exps;
  list<DAE.ComponentRef> crefs;
  BackendVarTransform.VariableReplacements repl;
algorithm
  (crefs,exps) := BackendVarTransform.getAllReplacements(replIn);
  (exps,crefs) := List.filterOnTrueSync(exps,Expression.isConst,crefs);
  repl := BackendVarTransform.emptyReplacements();
  replOut := BackendVarTransform.addReplacements(repl,crefs,exps,NONE());
end getOnlyConstantReplacements;

protected function updateStatementsInIfStmt "replaces the statements in the if statement
author:Waurich TUD 2014-04"
  input list<list<DAE.Statement>> stmtLstIn;
  input DAE.Statement origIf;
  output DAE.Statement ifStmtOut;
algorithm
  ifStmtOut := match(stmtLstIn,origIf)
    local
      DAE.Else els;
      DAE.Exp exp;
      DAE.ElementSource source;
      list<DAE.Statement> stmts;
      list<list<DAE.Statement>> rest;
    case(stmts::rest,DAE.STMT_IF(exp=exp,else_=els,source=source))
      algorithm
        els := updateStatementsInElse(rest,els);
      then
        DAE.STMT_IF(exp,stmts,els,source);
  end match;
end updateStatementsInIfStmt;

protected function updateStatementsInElse "replaces the statements in else
author:Waurich TUD 2014-04"
  input list<list<DAE.Statement>> stmtLstIn;
  input DAE.Else origElse;
  output DAE.Else elseOut;
algorithm
  elseOut := match(stmtLstIn,origElse)
    local
      DAE.Else els;
      DAE.Exp exp;
      list<DAE.Statement> stmts;
      list<list<DAE.Statement>> rest;
    case(stmts::rest,DAE.ELSEIF(exp=exp,else_=els))
      algorithm
        els := updateStatementsInElse(rest,els);
      then
        DAE.ELSEIF(exp,stmts,els);
    case(stmts::_,DAE.ELSE())
      then
        DAE.ELSE(stmts);
    case(_::_,DAE.NOELSE())
      then
        DAE.NOELSE();
  end match;
end updateStatementsInElse;

protected function makeAssignment
  input DAE.Exp lhs;
  input DAE.Exp rhs;
  input DAE.ElementSource source = DAE.emptyElementSource;
  output DAE.Statement stmtOut;
protected
  DAE.Type ty = Expression.typeof(rhs);
algorithm
  stmtOut := if Types.isArray(ty) then DAE.STMT_ASSIGN_ARR(ty,lhs,rhs,source) else DAE.STMT_ASSIGN(ty,lhs,rhs,source);
end makeAssignment;

// =============================================================================
// redeclare the varKinds (maybe some state candidates are vanished)
//
// =============================================================================

// =============================================================================
// convert tuple equations to several single equations
//
// =============================================================================

annotation(__OpenModelica_Interface="backend");
end EvaluateFunctions;

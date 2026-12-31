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

encapsulated package NBASSC
"file:        NBASSC.mo
 package:     NBASSC
 description: This file contains the functions which will perform analytical to structural singularity conversion.
"
public import DAE;
public import ExpressionBasics;
public import ExpressionDump;
public import ExpressionSimplify;

protected
  // NF imports
  import ComponentRef = NFComponentRef;
  import Expression = NFExpression;
  import NFFlatten.FunctionTreeImpl;
  import NFFunction.Function;
  import Operator = NFOperator;
  import SimplifyExp = NFSimplifyExp;
  import Type = NFType;

  // Backend imports
  import Adjacency = NBAdjacency;
  import NBAdjacency.{IntMatrix, Mapping};
  import ExpandExp = NFExpandExp;
  import Differentiate = NBDifferentiate;
  import NBDifferentiate.{DifferentiationType, DifferentiationArguments};
  import NBEquation.{EqData, Equation, EquationAttributes, EquationKind, EquationPointer, EquationPointers, Iterator};
  import Replacements = NBReplacements;
  import Solve = NBSolve;
  import NBSolve.Status;
  import BVariable = NBVariable;
  import NBVariable.{VariablePointers, VariablePointer, VarData};

  // Util imports
  import ErrorExt;
  import List;
  import UnorderedMap;
  import UnorderedSet;
  import Util;

public
  function main
    "Main function that resolves cyclic alias sets using Bareiss elimination."
    input list<Pointer<Equation>> eqns;
    input list<ComponentRef> vars;
    input Pointer<Integer> index;
    output list<Pointer<Equation>> resolved_eqns = {};
  protected
    array<list<Integer>> indices, values;
    Integer num_crefs, num_eqns, num_nonzero_val;
    array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
    Integer num_op, count_zero_row;
    UnorderedMap<EquationPointer, Expression>  lhs_map;
    array<Expression> lhs_array;
    Boolean singular;
  algorithm
    (indices, values, num_crefs, num_eqns, num_nonzero_val, lhs_map) := buildSparseRepresentation(eqns, vars);
    setMatrix(num_crefs, num_eqns, num_nonzero_val, indices, values);
    (indices, values) := performBareissElimination(indices, values);
    (num_op, op_modes, op_val1, op_val2, op_val3, op_val4, lhs_array) := applyRecordedOperations(lhs_map);
    // check if the matrix is singular
    (singular, count_zero_row) := checkSingularity(indices, num_eqns);
    if singular then
      tracebackZeroRows(eqns, vars, num_eqns, count_zero_row, num_op, op_modes, op_val1, op_val2, op_val3, op_val4);
    else
      // create new equations from the transformed matrix
      resolved_eqns := createEquations(vars, index, indices, values, num_eqns, lhs_array);
    end if;
    freeMatrix();
  end main;

  function buildSparseRepresentation
    "Builds the sparse matrix representation from the equation system."
    input list<Pointer<Equation>> eqns;
    input list<ComponentRef> vars;
    output array<list<Integer>> indices, values;
    output Integer num_crefs, num_eqns, num_nonzero_val;
    output UnorderedMap<EquationPointer, Expression>  lhs_map = UnorderedMap.new<Expression>(Equation.hash, Equation.isEqualPtr);
  protected
    Boolean b = true;
    list<ComponentRef> cref_lst;
    Expression res, diff_res, expr;
    DifferentiationArguments args;
    Integer diff_res_int, eqn_index, var_index, var_index1, var_index2;
    Tuple_Id id;
    UnorderedMap<Tuple_Id,Integer> diffs = UnorderedMap.new<Integer>(Tuple_Id.hash, Tuple_Id.isEqual);
    UnorderedSet<EquationPointer> int_eqns = UnorderedSet.new(Equation.hash, Equation.isEqualPtr);
    UnorderedSet<ComponentRef> int_crefs = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<EquationPointer,CrefLst> rows = UnorderedMap.new<CrefLst>(Equation.hash, Equation.isEqualPtr);
    UnorderedMap<ComponentRef, Expression> replacements = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    list<Integer>  lst_enum;
    list<EquationPointer> lst_eqns;
    list<ComponentRef> crefs_rows;
    UnorderedMap<EquationPointer, Integer>  enum_eqns;
    UnorderedMap<ComponentRef, Integer>  enum_crefs;
  algorithm
    for eq_ptr in eqns loop
      // find all crefs of vars in eqn
      cref_lst := Equation.collectCrefs(Pointer.access(eq_ptr), function Equation.collectFromMap(check_map = UnorderedMap.fromLists(vars, vars, ComponentRef.hash, ComponentRef.isEqual)));
      res := Equation.getResidualExp(Pointer.access(eq_ptr));
      args := Differentiate.DifferentiationArguments.default(NBDifferentiate.DifferentiationType.SIMPLE);
      b := true;
      for cr in cref_lst loop
        args.diffCref := cr;
        // differentiate eqn for cref
        diff_res := SimplifyExp.simplify(Differentiate.differentiateExpression(res, args));
        if isIntegerReal(diff_res) then // if diff is real; check if its an integer of type real
          diff_res_int := realInt(Expression.realValue(diff_res));
          id := TUPLE_ID(eq_ptr, cr);
          UnorderedMap.add(id, diff_res_int, diffs);
        elseif Type.isInteger(Expression.typeOf(diff_res)) then // if diff is integer
          diff_res_int := Expression.integerValue(diff_res);
          id := TUPLE_ID(eq_ptr, cr);
          UnorderedMap.add(id, diff_res_int, diffs);
        else
          // eqn is not part of linear system
          b := false;
          break;
        end if;
      end for;
      if b then
        UnorderedSet.add(eq_ptr, int_eqns);
        for cr in cref_lst loop
          UnorderedSet.add(cr, int_crefs);
          UnorderedMap.add(cr, Expression.makeZero(Equation.getType(Pointer.access(eq_ptr))), replacements);
        end for;
        UnorderedMap.add(eq_ptr, cref_lst, rows);
        expr := SimplifyExp.simplify(Expression.map(res, function Replacements.applySimpleExp(replacements = replacements)));
        UnorderedMap.add(eq_ptr, Expression.negate(expr), lhs_map);
      end if;
    end for;
    // enumerate sets
    lst_enum := List.intRange(UnorderedSet.size(int_eqns));
    enum_eqns := UnorderedMap.fromLists(eqns, lst_enum, Equation.hash, Equation.isEqualPtr);
    lst_enum := List.intRange(UnorderedSet.size(int_crefs));
    enum_crefs := UnorderedMap.fromLists(vars, lst_enum, ComponentRef.hash, ComponentRef.isEqual);
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Variable-to-column mapping:\n"+UnorderedMap.toString(enum_crefs, ComponentRef.toString, intString)+"\n");
    end if;
    indices := arrayCreate(UnorderedSet.size(int_eqns), {});
    values := arrayCreate(UnorderedSet.size(int_eqns), {});
    // create matrix elements for sparse matrix
    lst_eqns := UnorderedSet.toList(int_eqns);
    for eq_ptr in lst_eqns loop
      crefs_rows := UnorderedMap.getSafe(eq_ptr, rows, sourceInfo());
      var_index1 := UnorderedMap.getSafe(listGet(crefs_rows,1), enum_crefs, sourceInfo());
      var_index2 := UnorderedMap.getSafe(listGet(crefs_rows,2), enum_crefs, sourceInfo());
      if var_index1 > var_index2 then
        crefs_rows := listReverse(crefs_rows);
      end if;
      for cr in listReverse(crefs_rows) loop
        eqn_index := UnorderedMap.getSafe(eq_ptr, enum_eqns, sourceInfo());
        var_index := UnorderedMap.getSafe(cr, enum_crefs, sourceInfo());
        indices[eqn_index] := var_index :: indices[eqn_index];
        values[eqn_index] := UnorderedMap.getSafe(TUPLE_ID(eq_ptr,cr), diffs, sourceInfo()) :: values[eqn_index];
      end for;
    end for;
    // determine sparse matrix dimensions
    num_crefs := UnorderedSet.size(int_crefs);
    num_eqns := UnorderedSet.size(int_eqns);
    num_nonzero_val := UnorderedMap.size(diffs);
  end buildSparseRepresentation;

  function isIntegerReal
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.REAL() then exp.value == realInt(exp.value);
      else false;
    end match;
  end isIntegerReal;

  function performBareissElimination
    "Performs the Bareiss elimination procedure on the system matrix."
    input output array<list<Integer>> indices, values;
  algorithm
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Sparse matrix before applying the Bareiss algorithm:\n");
      printMatrix();
    end if;
    bareiss();
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Sparse matrix after applying the Bareiss algorithm:\n");
      printMatrix();
      print("\n");
    end if;
    indices := arrayCreate(arrayLength(indices),{});
    values := arrayCreate(arrayLength(values),{});
    getMatrix(indices,values);
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("List indices:\n");
      for i in 1:arrayLength(indices) loop
        print(List.toString(indices[i], intString) + "\n");
      end for;
      print("\nList values:");
      for i in 1:arrayLength(values) loop
        print(List.toString(values[i], intString) + "\n");
      end for;
      print("\n");
    end if;
  end performBareissElimination;

  function applyRecordedOperations
    "Applies the recorded Bareiss operations to the left-hand side expressions."
    input UnorderedMap<EquationPointer, Expression>  lhs_map;
    output Integer num_op;
    output array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
    output array<Expression> lhs_array;
  protected
    Integer mode;
  algorithm
    (num_op, op_modes, op_val1, op_val2, op_val3, op_val4) := getRecordedOperations();
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Number of operations: "+intString(num_op)+"\n");
    end if;
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("All operations:\n");
      print(Array.toString(op_modes, intString)+"\n");
      print(Array.toString(op_val1, intString)+"\n");
      print(Array.toString(op_val2, intString)+"\n");
      print(Array.toString(op_val3, intString)+"\n");
      print(Array.toString(op_val4, intString)+"\n");
    end if;
    // apply operations on left-hand side
    lhs_array := listArray(UnorderedMap.valueList(lhs_map));
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("\nlhs array: "+Array.toString(lhs_array, Expression.toString)+"\n");
    end if;
    for i in 1:num_op loop
      mode := op_modes[i];
      if Flags.isSet(Flags.DUMP_ASSC) then
        print("current op_mode: "+intString(mode)+"\n");
      end if;
      _:= match mode
        local
          Expression tmp_val, tmp_val1, tmp_val2;
          Integer gcd;
        case 0 algorithm // mode for pivot-update operation
          tmp_val1 := Expression.MULTARY(
              arguments = {Expression.makeInteger(op_val2[i]), lhs_array[op_val3[i]+1]},
              inv_arguments = {},
              operator = Operator.makeMul(Type.REAL()));
          tmp_val1:= SimplifyExp.simplify(tmp_val1);
          tmp_val2 := Expression.MULTARY(
              arguments = {Expression.makeInteger(op_val4[i]), lhs_array[op_val1[i]+1]},
              inv_arguments = {},
              operator = Operator.makeMul(Type.REAL()));
          tmp_val2:= SimplifyExp.simplify(tmp_val2);
          lhs_array[op_val3[i]+1]:= Expression.MULTARY(
              arguments = {tmp_val1},
              inv_arguments = {tmp_val2},
              operator = Operator.makeAdd(Type.REAL()));
          lhs_array[op_val3[i]+1] := SimplifyExp.simplify(lhs_array[op_val3[i]+1]);
          if Flags.isSet(Flags.DUMP_ASSC) then
            print("case 0, updated lhs_array: "+Array.toString(lhs_array, Expression.toString)+"\n");
          end if;
        then lhs_array;
        case 1 algorithm // mode for swap-rows operation
          tmp_val := lhs_array[op_val1[i]+1];
          lhs_array[op_val1[i]+1] := lhs_array[op_val2[i]+1];
          lhs_array[op_val2[i]+1] := tmp_val;
          if Flags.isSet(Flags.DUMP_ASSC) then
            print("case 1, updated lhs_array: "+Array.toString(lhs_array, Expression.toString)+"\n");
          end if;
        then lhs_array;
        case 2 algorithm // mode for gcd operation
          gcd := op_val2[i];
          lhs_array[op_val1[i]+1] := Expression.MULTARY(
              arguments = {lhs_array[op_val1[i]+1]},
              inv_arguments = {Expression.makeInteger(gcd)},
              operator = Operator.makeMul(Type.REAL()));
          lhs_array[op_val1[i]+1] := SimplifyExp.simplify(lhs_array[op_val1[i]+1]);
          if Flags.isSet(Flags.DUMP_ASSC) then
            print("case 2, updated lhs_array: "+Array.toString(lhs_array, Expression.toString)+"\n");
          end if;
        then lhs_array;
        else lhs_array;
      end match;
    end for;
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("final lhs_array: "+Array.toString(lhs_array, Expression.toString)+"\n\n");
    end if;
  end applyRecordedOperations;

  function getRecordedOperations
    "the operations recorded by the last Bareiss elimination"
    output Integer num_op;
    output array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
  protected
    array<Integer> nop = arrayCreate(1, -1);
  algorithm
    num_op := getNumberOfOperations(nop);
    op_modes := arrayCreate(num_op, -1);
    op_val1 := arrayCreate(num_op, -1);
    op_val2 := arrayCreate(num_op, -1);
    op_val3 := arrayCreate(num_op, -1);
    op_val4 := arrayCreate(num_op, -1);
    getOperations(op_modes, op_val1, op_val2, op_val3, op_val4);
  end getRecordedOperations;

  function checkSingularity
    "Detects singular matrices by checking for zero rows."
    input array<list<Integer>> indices;
    input Integer num_eqns;
    output Boolean singular = false;
    output Integer count_zero_row = 0;
  algorithm
    for i in 1:num_eqns loop
      if listLength(indices[i]) == 0 then
        count_zero_row := count_zero_row + 1;
      end if;
    end for;
    if count_zero_row > 0 then
      singular := true;
    end if;
  end checkSingularity;

  function tracebackZeroRows
    "Reconstructs the symbolic expression of each zero row and generates a detailed error message for singular systems."
    input list<Pointer<Equation>> eqns;
    input list<ComponentRef> vars;
    input Integer num_eqns, count_zero_row, num_op;
    input array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
  protected
    Integer current_zero_row;
    DAE.Exp exp_dae;
    String eq_str = "", str_all = "";
  algorithm
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Number of zero rows: "+intString(count_zero_row)+"\n");
    end if;
    // process each zero row generated during elimination
    for zero_row in 1:count_zero_row loop
      current_zero_row := num_eqns - zero_row;
      // reconstruct the linear combination that produced the zero row.
      exp_dae := traceEquation(current_zero_row, num_op, op_modes, op_val1, op_val2, op_val3, op_val4);
      if Flags.isSet(Flags.DUMP_ASSC) then
        print("Reconstructed zero row: "+ExpressionBasics.printExpStr(exp_dae)+"\n");
      end if;
      // collect equation information for the error message.
      for eq in 1:num_eqns loop
        eq_str :=  eq_str + "("+intString(eq-1)+"): " + Expression.toString(Util.getOption(Equation.getLHS(Pointer.access(listGet(eqns, eq))))) + " = " + Expression.toString(Util.getOption(Equation.getRHS(Pointer.access(listGet(eqns, eq))))) + "\n";
      end for;
      str_all := str_all + "The zero row in ("+ intString(current_zero_row) +") was produced by the following calculation: " + ExpressionBasics.printExpStr(exp_dae) + " with \n" + eq_str + "\n";
    end for;
    if Flags.isSet(Flags.DUMP_ASSC) then
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because sparse matrix is singular.\n" + str_all});
      fail();
    else
      Error.addMessage(Error.REDUNDANT_EQUALITIES, {stringDelimitList(
        list("  " + Expression.toString(Equation.getResidualExp(Pointer.access(eq))) + " = 0" for eq in redundantEquations(eqns, vars)), "\n")});
      fail();
    end if;
  end tracebackZeroRows;

  function redundantEquations
    "Removes the equations that determine a variable of their own, the others depend on each other."
    input output list<Pointer<Equation>> eqns;
    input list<ComponentRef> vars;
  protected
    UnorderedMap<ComponentRef, ComponentRef> var_map = UnorderedMap.fromLists(vars, vars, ComponentRef.hash, ComponentRef.isEqual);
    UnorderedMap<ComponentRef, Integer> count;
    list<tuple<Pointer<Equation>, list<ComponentRef>>> rows, rest;
    Boolean changed = true;

    function countCref
      input Option<Integer> old;
      output Integer new = Util.getOptionOrDefault(old, 0) + 1;
    end countCref;
  algorithm
    rows := list((eq, Equation.collectCrefs(Pointer.access(eq), function Equation.collectFromMap(check_map = var_map))) for eq in eqns);
    while changed loop
      count := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
      for row in rows loop
        for cref in Util.tuple22(row) loop
          UnorderedMap.addUpdate(cref, countCref, count);
        end for;
      end for;
      rest := list(row for row guard(not List.any(Util.tuple22(row), function isSingleCref(count = count))) in rows);
      changed := listLength(rest) < listLength(rows) and not listEmpty(rest);
      rows := if listEmpty(rest) then rows else rest;
    end while;
    eqns := list(Util.tuple21(row) for row in rows);
  end redundantEquations;

  function isSingleCref
    input ComponentRef cref;
    input UnorderedMap<ComponentRef, Integer> count;
    output Boolean b = UnorderedMap.getOrDefault(cref, count, 0) == 1;
  end isSingleCref;

  function traceEquation
    "Recursively reconstructs the expression of a matrix row by tracing back elimination operations."
    input Integer current_row, last_op;
    input array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
    output DAE.Exp exp_dae;
  protected
    list<DAE.Exp> expressions;
    Boolean found;
    Integer pre_op, pre_mode, row1, row2, factor1, factor2, gcd;
    DAE.Exp pivot_exp, update_exp;
  algorithm
    (found, pre_op, pre_mode, row1, row2, factor1, factor2, gcd) := findLastOperation(current_row, last_op, op_modes, op_val1, op_val2, op_val3, op_val4);
    if not found then
      exp_dae := DAE.CREF(DAE.CREF_IDENT("("+intString(current_row)+")", DAE.T_REAL_DEFAULT, {}), DAE.T_REAL_DEFAULT);
      return;
    end if;
    expressions := {};
    _:= match pre_mode
        case 0 algorithm // mode for pivot-update operation
          pivot_exp := traceEquation(row1, pre_op, op_modes, op_val1, op_val2, op_val3, op_val4);
          update_exp := traceEquation(row2, pre_op, op_modes, op_val1, op_val2, op_val3, op_val4);
          exp_dae := buildExpression(factor1, factor2, pivot_exp, update_exp);
          return;
        then pre_mode;
        case 1 algorithm // mode for swap-rows operation
          if row1 == current_row then
            exp_dae := traceEquation(row2, pre_op, op_modes, op_val1, op_val2, op_val3, op_val4);
          elseif row2 == current_row then
            exp_dae := traceEquation(row1, pre_op, op_modes, op_val1, op_val2, op_val3, op_val4);
          end if;
          return;
        then pre_mode;
        case 2 algorithm // mode for gcd operation
          //gcd := op_val2[i];
          exp_dae := DAE.BINARY(traceEquation(row1, pre_op, op_modes, op_val1, op_val2, op_val3, op_val4), DAE.DIV(DAE.T_REAL_DEFAULT), DAE.RCONST(gcd));
          return;
        then pre_mode;
        else pre_mode;
      end match;
    return;
  end traceEquation;

  function findLastOperation
    "Finds the last elimination operation affecting the given row and returns the required information to reconstruct the previous state."
    input Integer current_row, last_op;
    input array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
    output Boolean found = false;
    output Integer pre_op, pre_mode, row1, row2, factor1, factor2, gcd;
  algorithm
    (pre_op, pre_mode, row1, row2, factor1, factor2, gcd) := (0,0,0,0,0,0,0);
    // trace back how each zero row was created
    for op in last_op:-1:1 loop // each operation backwards
      // mode for pivot-update operation
      if op_val3[op] == current_row and op_modes[op] == 0 then
        pre_mode := 0;
        row1 := op_val1[op];
        row2 := op_val3[op];
        factor1 := op_val2[op];
        factor2 := op_val4[op];
        found := true;
        pre_op := op - 1;
        return;
      // mode for swap-rows operation
      elseif (op_val1[op] == current_row or op_val2[op] == current_row) and op_modes[op] == 1 then
        pre_mode := 1;
        row1 := op_val1[op];
        row2 := op_val2[op];
        found := true;
        pre_op := op - 1;
        return;
      // mode for gcd operation
      elseif op_val1[op] == current_row and op_modes[op] == 2 then
        pre_mode := 2;
        row1 := op_val1[op];
        gcd := op_val2[op];
        found := true;
        pre_op := op - 1;
        return;
      end if;
    end for;
  end findLastOperation;

  function buildExpression
    "Constructs the symbolic expression resulting from a pivot-update operation."
    input Integer factor_pivot, factor_update;
    input DAE.Exp pivot_exp, update_exp;
    output DAE.Exp exp_dae;
  protected
    DAE.Exp exp_dae_elem;
  algorithm
    // ToDo: switch to new simplify
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Step-by-step construction of the zero row:\n");
    end if;
    exp_dae := DAE.BINARY(DAE.BINARY(DAE.RCONST(factor_pivot), DAE.MUL(DAE.T_REAL_DEFAULT), update_exp),
                          DAE.SUB(DAE.T_REAL_DEFAULT),
                          DAE.BINARY(DAE.RCONST(factor_update), DAE.MUL(DAE.T_REAL_DEFAULT), pivot_exp));
    if Flags.isSet(Flags.DUMP_ASSC) then
      print(ExpressionBasics.printExpStr(exp_dae)+"\n");
    end if;
    (exp_dae, _) := ExpressionSimplify.simplify(exp_dae);
    if Flags.isSet(Flags.DUMP_ASSC) then
        print("Simplified expression: "+ExpressionBasics.printExpStr(exp_dae)+"\n");
    end if;
  end buildExpression;

  function createEquations
    "Creates new equations according to the replacements and resolves cyclic alias equations."
    input list<ComponentRef> vars;
    input Pointer<Integer> index;
    input array<list<Integer>> indices, values;
    input Integer num_eqns;
    input array<Expression> lhs_array;
    output list<Pointer<Equation>> resolved_eqns = {};
  protected
    Pointer<Equation> new_eq;
    Expression cref_exp, sub_exp, rhs, lhs;
    list<Integer> indices_list, values_list;
    Status status;
    Equation solved_eq;
  algorithm
    // iterate backwards due to upper-triangular dependency structure of the system
    for i in num_eqns:-1:1 loop
      rhs := Expression.makeInteger(0);
      for j in 1:listLength(indices[i]) loop
        indices_list := indices[i];
        cref_exp := Expression.fromCref(listGet(vars,listGet(indices_list, j)+1)); // indices are 0-based, Modelica lists are 1-based
        values_list := values[i];
        sub_exp := Expression.MULTARY(
            arguments = {cref_exp, Expression.makeInteger(listGet(values_list, j))},
            inv_arguments = {},
            operator = Operator.makeMul(Type.REAL()));
        sub_exp := SimplifyExp.simplify(sub_exp);
        rhs := Expression.MULTARY(
            arguments = {rhs, sub_exp},
            inv_arguments = {},
            operator = Operator.makeAddCheckType(Expression.typeOf(sub_exp)));
      end for;
      rhs := SimplifyExp.simplify(rhs);
      if Flags.isSet(Flags.DUMP_ASSC) then
        print("rhs: "+Expression.toString(rhs)+"\n");
      end if;
      new_eq := Equation.makeAssignment(rhs, lhs_array[i], index, NBEquation.TMP_STR, Iterator.EMPTY(), EquationAttributes.default(EquationKind.UNKNOWN, false));
      if Flags.isSet(Flags.DUMP_ASSC) then
        print("new_eq: "+Equation.toString(Pointer.access(new_eq))+"\n");
      end if;
      // solve equation for variable to eliminate cyclic dependencies
      (solved_eq,status, _) := Solve.solveBody(Pointer.access(new_eq), listGet(vars,i), UnorderedMap.new<Function>(AbsynUtil.pathHash, AbsynUtil.pathEqual));
      if Flags.isSet(Flags.DUMP_ASSC) then
        print("solved_eq: "+Equation.toString(solved_eq)+"\n");
      end if;
      resolved_eqns := Pointer.create(solved_eq) :: resolved_eqns;
    end for;
    if Flags.isSet(Flags.DUMP_ASSC) then
      print("Number of equations: "+intString(listLength(resolved_eqns))+"\n");
      for eq_ptr in resolved_eqns loop
        print("eq_ptr: "+Equation.toString(Pointer.access(eq_ptr))+"\n");
      end for;
    end if;
  end createEquations;

  function setMatrix
    input Integer nv                "number of variables";
    input Integer ne                "number of equations";
    input Integer nz                "number of nonzero values";
    input array<list<Integer>> adj  "adjacency matrix";
    input array<list<Integer>> val  "value matrix";
    external "C" ASSC_setMatrix(nv,ne,nz,adj,val);
  end setMatrix;

  function getMatrix
    input array<list<Integer>> adj  "adjacency matrix";
    input array<list<Integer>> val  "value matrix";
    external "C" ASSC_getMatrix(adj,val);
  end getMatrix;

  function freeMatrix
    external "C" ASSC_freeMatrix();
  end freeMatrix;

  function printMatrix
    external "C" ASSC_printMatrix();
  end printMatrix;

  function bareiss
    external "C" ASSC_bareiss();
  end bareiss;

  function getNumberOfOperations
    input array<Integer> nop /* always size 1 */;
    output Integer num;
    external "C" num=ASSC_getNumberOfOperations(nop);
  end getNumberOfOperations;

  function getOperations
    input array<Integer> op_modes;
    input array<Integer> op_val1;
    input array<Integer> op_val2;
    input array<Integer> op_val3;
    input array<Integer> op_val4;
    external "C" ASSC_getOperations(op_modes, op_val1, op_val2, op_val3, op_val4);
  end getOperations;

  uniontype IntegerRows
    "The scalar rows of the structural 2-core with the coefficients of their unknowns.
    Rows and columns are the scalar indices of the adjacency mapping."
    record INTEGER_ROWS
      IntMatrix m                   "row -> columns, payload: integer coefficient, 0 if not integer";
      array<Expression> residuals   "scalar residual of each row of m";
      array<Boolean> opaque         "row has unknowns that are not scalarized";
      UnorderedMap<Integer, ComponentRef> names "column -> scalar unknown";
      Integer size                  "number of rows of m";
      Mapping mapping;
      EquationPointers equations;
    end INTEGER_ROWS;

    function create
      "The rows (scalar indices) of the equations and their unknowns of cols, the
      others are known. Equations that are not scalarized here (resizable, algorithms,
      if, when, ...) have no rows. That can only hide cycles, never add one."
      input EquationPointers equations;
      input UnorderedMap<ComponentRef, Integer> var_map;
      input Mapping mapping;
      input array<Boolean> rows;
      input array<Boolean> cols;
      output IntegerRows int_rows;
    protected
      Integer n_rows = arrayLength(mapping.eqn_StA), r = 1, row, start, len, size = 0;
      IntMatrix.Builder b = IntMatrix.newBuilder(0, true);
      array<Expression> residuals = arrayCreate(n_rows, Expression.EMPTY(Type.REAL()));
      array<Boolean> opaque = arrayCreate(n_rows, false);
      UnorderedMap<Integer, ComponentRef> names = UnorderedMap.new<ComponentRef>(Util.id, intEq);
      list<Integer> indices;
      list<tuple<Integer, Integer>> edges;
    algorithm
      // rows that cannot be expanded or differentiated have no edges, not an error
      ErrorExt.setCheckpoint(getInstanceName());
      while r <= n_rows loop
        if not rows[r] then
          r := r + 1;
          continue;
        end if;
        (start, len) := mapping.eqn_AtS[mapping.eqn_StA[r]];
        indices := list(i - start for i guard rows[i] in r:start + len - 1);
        for res in scalarRows(EquationPointers.getEqnAt(equations, mapping.eqn_StA[r]), indices) loop
          row :: indices := indices;
          row := start + row;
          residuals[row] := res;
          (edges, opaque[row]) := rowEdges(res, var_map, mapping, cols, names);
          for edge in edges loop
            IntMatrix.builderAddAux(b, row, Util.tuple21(edge), Util.tuple22(edge));
          end for;
          size := size + 1;
        end for;
        r := start + len;
      end while;
      ErrorExt.rollBack(getInstanceName());
      int_rows := INTEGER_ROWS(IntMatrix.fromBuilder(b, n_rows), residuals, opaque, names, size, mapping, equations);
    end create;

    function scalarRows
      "the scalar residuals of the given rows (zero based, sorted) of an equation with
      fixed size, empty if it cannot be scalarized"
      input Pointer<Equation> eqn_ptr;
      input list<Integer> indices;
      output list<Expression> rows;
    protected
      Equation eqn = Pointer.access(eqn_ptr);
      Expression res;
      Boolean expanded;
    algorithm
      try
        rows := match eqn
          case Equation.SCALAR_EQUATION() then {Equation.getResidualExp(eqn, dump = false)};
          case Equation.ARRAY_EQUATION() guard(not Equation.isResizable(eqn_ptr)) algorithm
            (res, expanded) := ExpandExp.expand(Equation.getResidualExp(eqn, dump = false));
          then if expanded then selectRows(Expression.arrayScalarElements(res), indices, Equation.size(eqn_ptr)) else {};
          case Equation.FOR_EQUATION() guard(Equation.isSingleBodyFor(eqn) and not Iterator.isResizable(eqn.iter))
          then Equation.forArrayBodyRowResiduals(eqn, indices, false);
          else {};
        end match;
        rows := list(SimplifyExp.simplify(Expression.map(Util.tuple21(ExpandExp.expand(row)), Solve.expandReduction)) for row in rows);
      else
        rows := {};
      end try;
    end scalarRows;

    function selectRows
      "the elements at the given zero based indices, empty if the size does not match"
      input list<Expression> elements;
      input list<Integer> indices;
      input Integer size;
      output list<Expression> rows = {};
    protected
      array<Expression> arr = listArray(elements);
    algorithm
      if arrayLength(arr) == size then
        rows := list(arr[i + 1] for i in indices);
      end if;
    end selectRows;

    function rowEdges
      "The columns of the unknowns of a row with their integer coefficients, 0 if not integer.
      The rows come from the structural 2-core, where no unknown becomes known, so a row
      with one non-integer coefficient takes no part and the others are not computed."
      input Expression row;
      input UnorderedMap<ComponentRef, Integer> var_map;
      input Mapping mapping;
      input array<Boolean> cols;
      input UnorderedMap<Integer, ComponentRef> names;
      output list<tuple<Integer, Integer>> edges;
      output Boolean opaque = false;
    protected
      UnorderedMap<Integer, Integer> row_map = UnorderedMap.new<Integer>(Util.id, intEq);
      DifferentiationArguments args = DifferentiationArguments.default(DifferentiationType.SIMPLE);
      Option<Expression> diff;
      Type ty;
      Integer col, coeff;
      Boolean integer = true;
    algorithm
      for cref in UnorderedSet.toList(Expression.extractCrefs(row)) loop
        if UnorderedMap.contains(ComponentRef.stripSubscriptsAll(cref), var_map) then
          ty := ComponentRef.getSubscriptedType(cref);
          if Type.isScalarBuiltin(ty) then
            col := column(cref, var_map, mapping, cols);
            if col > 0 then
              coeff := 0;
              if integer then
                (args, diff) := Adjacency.Solvability.coefficient(row, cref, args);
                coeff := match diff
                  local
                    Expression exp;
                  case SOME(exp) then Util.getOptionOrDefault(integerValue(exp), 0);
                  else 0;
                end match;
                integer := coeff <> 0;
              end if;
              addEdge(col, coeff, row_map);
              UnorderedMap.tryAdd(col, cref, names);
            end if;
          elseif Type.isArray(ty) and not Type.isResizable(ty) and Type.isScalarBuiltin(Type.arrayElementType(ty)) then
            for elem in ComponentRef.scalarize(cref, false) loop
              col := column(elem, var_map, mapping, cols);
              if col > 0 then
                integer := false;
                addEdge(col, 0, row_map);
                UnorderedMap.tryAdd(col, elem, names);
              end if;
            end for;
          else
            opaque := true;
          end if;
        end if;
      end for;
      edges := UnorderedMap.toList(row_map);
    end rowEdges;

    function column
      "the scalar index of an unknown if it is set in cols, otherwise -1"
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, Integer> var_map;
      input Mapping mapping;
      input array<Boolean> cols;
      output Integer col = -1;
    protected
      ComponentRef stripped = ComponentRef.stripSubscriptsAll(cref);
      list<Integer> scal_indices;
    algorithm
      try
        scal_indices := Mapping.getVarScalIndices(UnorderedMap.getSafe(stripped, var_map, sourceInfo()), mapping,
          ComponentRef.subscriptsAllWithWholeFlat(cref), Type.arrayDims(ComponentRef.getSubscriptedType(stripped, true)));
        if List.hasOneElement(scal_indices) and cols[listHead(scal_indices)] then
          col := listHead(scal_indices);
        end if;
      else
      end try;
    end column;

    function addEdge
      "an unknown that occurs twice in a row, e.g. as x[1] and in x, has no known coefficient"
      input Integer col;
      input Integer coeff;
      input UnorderedMap<Integer, Integer> row_map;
    algorithm
      if UnorderedMap.contains(col, row_map) then
        UnorderedMap.add(col, 0, row_map);
      else
        UnorderedMap.add(col, coeff, row_map);
      end if;
    end addEdge;

    function integerValue
      "nonzero integer literals and integral real literals, small enough for 32 bit"
      input Expression exp;
      output Option<Integer> value;
    algorithm
      value := match exp
        case Expression.INTEGER() guard(exp.value <> 0 and abs(exp.value) < 1073741824) then SOME(exp.value);
        case Expression.REAL() guard(exp.value <> 0.0 and abs(exp.value) < 1073741824.0
          and exp.value == intReal(realInt(exp.value))) then SOME(realInt(exp.value));
        else NONE();
      end match;
    end integerValue;

    function rowEquation
      input IntegerRows int_rows;
      input Integer row;
      output Pointer<Equation> eqn_ptr = EquationPointers.getEqnAt(int_rows.equations, int_rows.mapping.eqn_StA[row]);
    end rowEquation;

    function localIndex
      "the zero based row of the equation"
      input IntegerRows int_rows;
      input Integer row;
      output Integer index = row - Util.tuple21(int_rows.mapping.eqn_AtS[int_rows.mapping.eqn_StA[row]]);
    end localIndex;

    function rowString
      input IntegerRows int_rows;
      input Integer row;
      output String str;
    algorithm
      str := Expression.toString(int_rows.residuals[row]) + " = 0 (row " + intString(localIndex(int_rows, row) + 1)
        + " of " + ComponentRef.toString(Equation.getEqnName(rowEquation(int_rows, row))) + ")";
    end rowString;
  end IntegerRows;

  uniontype CyclicCore
    "a connected part of the 2-core of the integer graph"
    record CYCLIC_CORE
      list<Integer> rows;
      list<Integer> cols;
    end CYCLIC_CORE;

    function toString
      input CyclicCore core;
      input IntegerRows int_rows;
      input Integer index;
      output String str;
    algorithm
      str := "[ASSC] cyclic core " + intString(index) + " (" + intString(listLength(core.rows)) + " rows, "
        + intString(listLength(core.cols)) + " unknowns)\n"
        + stringDelimitList(list("\t" + IntegerRows.rowString(int_rows, r) for r in core.rows), "\n") + "\n"
        + "\tunknowns: " + stringDelimitList(list(ComponentRef.toString(UnorderedMap.getSafe(c, int_rows.names, sourceInfo())) for c in core.cols), ", ") + "\n";
    end toString;
  end CyclicCore;

  function cyclicCores
    "The parts of the integer rows that can contain a zero row:
    1. a row with exactly one unknown left determines it, the unknown becomes known
       (forced in every matching, also for nonlinear rows).
    2. only rows whose unknowns left all have integer coefficients take part.
    3. an unknown in at most one of these rows cannot cancel, it is removed with its row.
    The connected parts of what is left (the 2-core) are the cyclic cores. Rule 3 makes
    nothing known, so rule 1 is applied first to its fixed point."
    input IntegerRows int_rows;
    input Integer n_cols;
    output list<CyclicCore> cores = peel(int_rows.m, true, int_rows.opaque, n_cols);
  end cyclicCores;

  function peel
    "the 2-core by the rules of cyclicCores, an edge (col, 0) is not integer.
    Works on the pieces of m and its transpose: rows can share sections."
    input IntMatrix m "row -> columns";
    input Boolean coefficients "the payload of m are the coefficients, otherwise all are integer";
    input array<Boolean> opaque;
    input Integer n_cols;
    output list<CyclicCore> cores = {};
  protected
    Integer n_rows = IntMatrix.rows(m), col;
    IntMatrix mT = IntMatrix.transpose(m, n_cols);
    array<Integer> data = IntMatrix.entries(m), aux = IntMatrix.payload(m);
    array<Integer> pstart = IntMatrix.pieceStarts(m), plen = IntMatrix.pieceLengths(m);
    array<Integer> dataT = IntMatrix.entries(mT);
    array<Integer> pstartT = IntMatrix.pieceStarts(mT), plenT = IntMatrix.pieceLengths(mT);
    array<Integer> n_active = arrayCreate(n_rows, 0), degree = arrayCreate(n_cols, 0);
    array<Boolean> known = arrayCreate(n_cols, false), done = arrayCreate(n_rows, false);
    array<Boolean> eligible = arrayCreate(n_rows, false), removed = arrayCreate(n_cols, false);
    array<Boolean> row_visited = arrayCreate(n_rows, false), col_visited = arrayCreate(n_cols, false);
    list<Integer> queue = {}, rows, cols;
    Integer r, c, r2;
    Boolean is_row;
    list<tuple<Integer, Boolean>> stack;
  algorithm
    for r in 1:n_rows loop
      n_active[r] := IntMatrix.rowLength(m, r);
      if n_active[r] == 1 and not opaque[r] then
        queue := r :: queue;
      end if;
    end for;

    // 1. rows with one unknown left determine it
    while not listEmpty(queue) loop
      r :: queue := queue;
      if not done[r] and n_active[r] == 1 then
        done[r] := true;
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          for k in pstart[p]:pstart[p] + plen[p] - 1 loop
            col := data[k];
            if not known[col] then
              known[col] := true;
              for pT in mT.first[col]:mT.first[col] + mT.pieces[col] - 1 loop
                for kT in pstartT[pT]:pstartT[pT] + plenT[pT] - 1 loop
                  r2 := dataT[kT];
                  n_active[r2] := n_active[r2] - 1;
                  if n_active[r2] == 1 and not done[r2] and not opaque[r2] then
                    queue := r2 :: queue;
                  end if;
                end for;
              end for;
            end if;
          end for;
        end for;
      end if;
    end while;

    // 2. rows with integer coefficients for all unknowns left
    for r in 1:n_rows loop
      eligible[r] := not (done[r] or opaque[r]) and n_active[r] >= 2;
      if eligible[r] and coefficients then
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          for k in pstart[p]:pstart[p] + plen[p] - 1 loop
            if aux[k] == 0 and not known[data[k]] then
              eligible[r] := false;
            end if;
          end for;
        end for;
      end if;
      if eligible[r] then
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          for k in pstart[p]:pstart[p] + plen[p] - 1 loop
            col := data[k];
            if not known[col] then
              degree[col] := degree[col] + 1;
            end if;
          end for;
        end for;
      end if;
    end for;

    // 3. unknowns that cannot cancel
    queue := list(c for c guard(not known[c] and degree[c] <= 1) in 1:n_cols);
    while not listEmpty(queue) loop
      c :: queue := queue;
      if not removed[c] then
        removed[c] := true;
        for pT in mT.first[c]:mT.first[c] + mT.pieces[c] - 1 loop
          for kT in pstartT[pT]:pstartT[pT] + plenT[pT] - 1 loop
            r := dataT[kT];
            if eligible[r] then
              eligible[r] := false;
              for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
                for k in pstart[p]:pstart[p] + plen[p] - 1 loop
                  col := data[k];
                  if not (known[col] or removed[col]) then
                    degree[col] := degree[col] - 1;
                    if degree[col] <= 1 then
                      queue := col :: queue;
                    end if;
                  end if;
                end for;
              end for;
            end if;
          end for;
        end for;
      end if;
    end while;

    // connected parts of the 2-core
    for s in 1:n_rows loop
      if eligible[s] and not row_visited[s] then
        row_visited[s] := true;
        stack := {(s, true)};
        rows := {};
        cols := {};
        while not listEmpty(stack) loop
          (r, is_row) :: stack := stack;
          if is_row then
            rows := r :: rows;
            for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
              for k in pstart[p]:pstart[p] + plen[p] - 1 loop
                col := data[k];
                if not (known[col] or col_visited[col]) then
                  col_visited[col] := true;
                  stack := (col, false) :: stack;
                end if;
              end for;
            end for;
          else
            cols := r :: cols;
            for pT in mT.first[r]:mT.first[r] + mT.pieces[r] - 1 loop
              for kT in pstartT[pT]:pstartT[pT] + plenT[pT] - 1 loop
                r2 := dataT[kT];
                if eligible[r2] and not row_visited[r2] then
                  row_visited[r2] := true;
                  stack := (r2, true) :: stack;
                end if;
              end for;
            end for;
          end if;
        end while;
        cores := CYCLIC_CORE(List.sort(rows, intGt), List.sort(cols, intGt)) :: cores;
      end if;
    end for;
    cores := listReverse(cores);
  end peel;

  uniontype ZeroRow
    "a combination of rows that has no unknown of its cyclic core left"
    record ZERO_ROW
      Integer row                                 "the row that became zero";
      list<tuple<Integer, Integer>> combination   "(row, factor)";
      Expression residual                         "the combination, only knowns left";
    end ZERO_ROW;

    function toString
      input ZeroRow zero_row;
      input IntegerRows int_rows;
      output String str;
    algorithm
      str := "[ASSC] zero row from the equations:\n"
        + stringDelimitList(list("\t" + intString(Util.tuple22(tpl)) + " * (" + IntegerRows.rowString(int_rows, Util.tuple21(tpl)) + ")"
            for tpl in zero_row.combination), "\n") + "\n";
    end toString;
  end ZeroRow;

  constant Integer COMB_LIMIT = 536870911 "2^29 - 1, sums of two values stay below 2^30 (32 bit omc)";

  function zeroRows
    "The zero rows of a cyclic core by the Bareiss elimination of its integer rows.
    Fails on an integer overflow."
    input CyclicCore core;
    input IntegerRows int_rows;
    output list<ZeroRow> zero_rows = {};
  protected
    array<Integer> rows = listArray(core.rows), perm;
    Integer n_rows = arrayLength(rows), n_cols = listLength(core.cols), nz = 0, num_op, col, coeff;
    UnorderedMap<Integer, Integer> col_index = UnorderedMap.new<Integer>(Util.id, intEq);
    array<list<Integer>> indices, values;
    list<tuple<Integer, Integer>> row_entries;
    array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
    array<array<Integer>> comb;
    array<Integer> factors;
    list<tuple<Integer, Integer>> combination;
  algorithm
    for c in core.cols loop
      UnorderedMap.add(c, UnorderedMap.size(col_index) + 1, col_index);
    end for;
    indices := arrayCreate(n_rows, {});
    values := arrayCreate(n_rows, {});
    for i in 1:n_rows loop
      row_entries := {};
      for edge in IntMatrix.toPayloadList(int_rows.m, rows[i]) loop
        (col, coeff) := edge;
        if UnorderedMap.contains(col, col_index) then
          row_entries := (UnorderedMap.getSafe(col, col_index, sourceInfo()), coeff) :: row_entries;
        end if;
      end for;
      row_entries := List.sort(row_entries, Util.compareTupleIntGt);
      indices[i] := list(Util.tuple21(e) for e in row_entries);
      values[i] := list(Util.tuple22(e) for e in row_entries);
      nz := nz + listLength(row_entries);
    end for;

    setMatrix(n_cols, n_rows, nz, indices, values);
    try
      bareiss();
    else
      freeMatrix();
      fail();
    end try;
    indices := arrayCreate(n_rows, {});
    values := arrayCreate(n_rows, {});
    getMatrix(indices, values);
    (num_op, op_modes, op_val1, op_val2, op_val3, op_val4) := getRecordedOperations();
    freeMatrix();

    if not Array.any(indices, listEmpty) then
      return;
    end if;
    (comb, perm) := replayCombinations(n_rows, num_op, op_modes, op_val1, op_val2, op_val3, op_val4);
    for i in 1:n_rows loop
      if listEmpty(indices[i]) then
        combination := {};
        factors := comb[i];
        for k in n_rows:-1:1 loop
          if factors[k] <> 0 then
            combination := (rows[k], factors[k]) :: combination;
          end if;
        end for;
        zero_rows := ZERO_ROW(rows[perm[i]], combination, zeroRowResidual(combination, core, int_rows)) :: zero_rows;
      end if;
    end for;
    zero_rows := listReverse(zero_rows);
  end zeroRows;

  function replayCombinations
    "Applies the recorded operations to the identity: comb[i] holds factors of the original
    rows that are proportional to logical row i, perm[i] its original row. A GCD division
    can make factors fractions, so each row keeps a denominator; the zero rows only need
    the proportional factors."
    input Integer n_rows;
    input Integer num_op;
    input array<Integer> op_modes, op_val1, op_val2, op_val3, op_val4;
    output array<array<Integer>> comb = arrayCreate(n_rows, arrayCreate(0, 0));
    output array<Integer> perm = arrayCreate(n_rows, 0);
  protected
    array<Integer> denom = arrayCreate(n_rows, 1);
    array<Integer> tmp, pivot;
    Integer k, i, pv, uv, d, p;
  algorithm
    for r in 1:n_rows loop
      tmp := arrayCreate(n_rows, 0);
      tmp[r] := 1;
      comb[r] := tmp;
      perm[r] := r;
    end for;
    for op in 1:num_op loop
      if op_modes[op] == 0 then
        // row_i := pv * row_i - uv * row_k with row = comb / denom
        (k, pv, i, uv) := (op_val1[op] + 1, op_val2[op], op_val3[op] + 1, op_val4[op]);
        (tmp, pivot) := (comb[i], comb[k]);
        for j in 1:n_rows loop
          tmp[j] := checkedSub(checkedMul(checkedMul(pv, tmp[j]), denom[k]), checkedMul(checkedMul(uv, pivot[j]), denom[i]));
        end for;
        denom[i] := checkedMul(denom[i], denom[k]);
        reduceCombination(comb[i], denom, i);
      elseif op_modes[op] == 1 then
        (k, i) := (op_val1[op] + 1, op_val2[op] + 1);
        tmp := comb[k];
        comb[k] := comb[i];
        comb[i] := tmp;
        (d, p) := (denom[k], perm[k]);
        denom[k] := denom[i];
        perm[k] := perm[i];
        denom[i] := d;
        perm[i] := p;
      elseif op_modes[op] == 2 then
        i := op_val1[op] + 1;
        denom[i] := checkedMul(denom[i], op_val2[op]);
        reduceCombination(comb[i], denom, i);
      end if;
    end for;
  end replayCombinations;

  function reduceCombination
    "divides the factors and the denominator of a row by their gcd"
    input array<Integer> factors;
    input array<Integer> denom;
    input Integer i;
  protected
    Integer g = abs(denom[i]);
  algorithm
    for v in factors loop
      g := Util.gcd(g, abs(v));
    end for;
    if g > 1 then
      for j in 1:arrayLength(factors) loop
        factors[j] := intDiv(factors[j], g);
      end for;
      denom[i] := intDiv(denom[i], g);
    end if;
  end reduceCombination;

  function checkedMul
    input Integer a;
    input Integer b;
    output Integer c;
  algorithm
    if a <> 0 and b <> 0 and abs(a) > intDiv(COMB_LIMIT, abs(b)) then
      fail();
    end if;
    c := a * b;
  end checkedMul;

  function checkedSub
    input Integer a;
    input Integer b;
    output Integer c = a - b;
  algorithm
    if abs(c) > COMB_LIMIT then
      fail();
    end if;
  end checkedSub;

  function zeroRowResidual
    "the combination of the rows with the unknowns of the core replaced by zero"
    input list<tuple<Integer, Integer>> combination;
    input CyclicCore core;
    input IntegerRows int_rows;
    output Expression residual = Expression.REAL(0.0);
  protected
    UnorderedSet<ComponentRef> crefs = UnorderedSet.fromList(list(UnorderedMap.getSafe(c, int_rows.names, sourceInfo()) for c in core.cols), ComponentRef.hash, ComponentRef.isEqual);
    Integer row, factor;
  algorithm
    for tpl in combination loop
      (row, factor) := tpl;
      residual := Expression.BINARY(residual, Operator.makeAdd(Type.REAL()), match factor
        case 1 then int_rows.residuals[row];
        case -1 then Expression.negate(int_rows.residuals[row]);
        else Expression.BINARY(Expression.REAL(intReal(factor)), Operator.makeMul(Type.REAL()), int_rows.residuals[row]);
      end match);
    end for;
    residual := SimplifyExp.simplify(Expression.map(residual, function zeroCref(crefs = crefs)));
  end zeroRowResidual;

  function zeroCref
    input output Expression exp;
    input UnorderedSet<ComponentRef> crefs;
  algorithm
    exp := match exp
      case Expression.CREF() guard(UnorderedSet.contains(exp.cref, crefs)) then Expression.REAL(0.0);
      else exp;
    end match;
  end zeroCref;

  type RowReplacements = list<tuple<Integer, Expression>> "(zero based row, residual)";

  function resolveCyclicCores
    "ASSC on the acausal system: each zero row of a cyclic core replaces one of its
    rows. Scalar equations are replaced in place, rows of for and array equations are
    split off."
    input output EquationPointers equations;
    input VariablePointers unknowns;
    input output EqData eqData;
    input Adjacency.Matrix adj "matching adjacency of equations and unknowns";
    output Boolean changed = false;
  protected
    IntegerRows int_rows;
    list<CyclicCore> cores;
    Boolean dump = Flags.isSet(Flags.DUMP_ASSC);
    list<ZeroRow> zero_rows;
    UnorderedMap<Integer, Integer> row_count;
    UnorderedMap<Pointer<Equation>, RowReplacements> splits = UnorderedMap.new<RowReplacements>(Equation.hash, Equation.equalName);
    list<Pointer<Equation>> removed = {}, added = {};
    Pointer<Equation> eqn_ptr;
    Integer i = 1, row;
  algorithm
    (int_rows, cores) := integerCores(equations, unknowns, adj);
    if listEmpty(cores) and not dump then
      return;
    end if;
    if dump then
      print("[ASSC] " + intString(listLength(cores)) + " cyclic cores in the integer graph ("
        + intString(int_rows.size) + " rows, " + intString(UnorderedMap.size(int_rows.names)) + " unknowns)\n");
    end if;
    for core in cores loop
      if dump then
        print(CyclicCore.toString(core, int_rows, i));
      end if;
      i := i + 1;
      if listLength(core.rows) > Flags.getConfigInt(Flags.MAX_SIZE_ASSC) then
        if dump then print("[ASSC] skipped: more rows than --maxSizeASSC\n"); end if;
        continue;
      end if;
      try
        zero_rows := zeroRows(core, int_rows);
      else
        if dump then print("[ASSC] skipped: integer overflow\n"); end if;
        continue;
      end try;

      // a row can only be replaced if no other zero row of the core needs it
      row_count := UnorderedMap.new<Integer>(Util.id, intEq);
      for zero_row in zero_rows loop
        for tpl in zero_row.combination loop
          UnorderedMap.addUpdate(Util.tuple21(tpl), function countRow(), row_count);
        end for;
      end for;

      for zero_row in zero_rows loop
        if dump then
          print(ZeroRow.toString(zero_row, int_rows));
        end if;
        row := chooseRow(zero_row, int_rows, row_count);
        if row < 0 then
          if dump then print("[ASSC] skipped: no row of the combination can be replaced\n"); end if;
          continue;
        end if;
        eqn_ptr := IntegerRows.rowEquation(int_rows, row);
        changed := true;
        if dump then
          print("[ASSC] the equation: " + IntegerRows.rowString(int_rows, row) + "\n"
            + "[ASSC] is " + (if isScalarEquation(eqn_ptr) then "" else "split off and ")
            + "replaced by: " + Expression.toString(zero_row.residual) + " = 0\n");
        end if;
        if isScalarEquation(eqn_ptr) then
          Pointer.update(eqn_ptr, Equation.makeAssignmentUpdate(Pointer.access(eqn_ptr), zero_row.residual,
            Expression.REAL(0.0), Iterator.EMPTY(), Equation.getAttributes(Pointer.access(eqn_ptr))));
        else
          UnorderedMap.addUpdate(eqn_ptr, function addSplit(split = (IntegerRows.localIndex(int_rows, row), zero_row.residual)), splits);
        end if;
      end for;
    end for;

    for tpl in UnorderedMap.toList(splits) loop
      (eqn_ptr, _) := tpl;
      removed := eqn_ptr :: removed;
      added := listAppend(splitRows(eqn_ptr, Util.tuple22(tpl), EqData.getUniqueIndex(eqData)), added);
    end for;
    if not listEmpty(removed) then
      equations := EquationPointers.removeList(removed, equations);
      eqData := EqData.removeList(removed, eqData);
      equations := EquationPointers.addList(added, equations);
      eqData := EqData.addTypedList(eqData, added, EqData.EqType.CONTINUOUS, false);
      equations := EquationPointers.compress(equations);
    end if;
  end resolveCyclicCores;

  function integerCores
    "The structural 2-core of the adjacency (peel without rule 2) contains all integer
    cyclic cores, as rule 2 only removes edges. Coefficients are only computed for its
    rows; unknowns outside of it are known."
    input EquationPointers equations;
    input VariablePointers unknowns;
    input Adjacency.Matrix adj;
    output IntegerRows int_rows;
    output list<CyclicCore> cores = {};
  protected
    IntMatrix m, mT;
    Mapping mapping;
    list<CyclicCore> structural;
    array<Boolean> rows, cols;
  algorithm
    (m, mT, mapping) := match adj
      case Adjacency.Matrix.FINAL() then (adj.m, adj.mT, adj.mapping);
      else (IntMatrix.new(0), IntMatrix.new(0), Mapping.empty());
    end match;
    structural := peel(m, false, arrayCreate(IntMatrix.rows(m), false), IntMatrix.rows(mT));

    rows := arrayCreate(IntMatrix.rows(m), false);
    cols := arrayCreate(IntMatrix.rows(mT), false);
    for core in structural loop
      for c in core.cols loop
        cols[c] := true;
      end for;
      for r in core.rows loop
        rows[r] := true;
      end for;
    end for;
    int_rows := IntegerRows.create(equations, unknowns.map, mapping, rows, cols);
    if not listEmpty(structural) then
      cores := cyclicCores(int_rows, IntMatrix.rows(mT));
    end if;
  end integerCores;

  function chooseRow
    "The row that became zero was never a pivot, so no other zero row needs it. A row
    of a for or array equation has to be split off; take a scalar row of the
    combination instead if no other zero row needs it. -1 if no row can be replaced."
    input ZeroRow zero_row;
    input IntegerRows int_rows;
    input UnorderedMap<Integer, Integer> row_count;
    output Integer row = zero_row.row;
  protected
    Integer r;
  algorithm
    if not isScalarEquation(IntegerRows.rowEquation(int_rows, row)) then
      for tpl in zero_row.combination loop
        r := Util.tuple21(tpl);
        if isScalarEquation(IntegerRows.rowEquation(int_rows, r)) and UnorderedMap.getSafe(r, row_count, sourceInfo()) == 1 then
          row := r;
          return;
        end if;
      end for;
      if not isSplittable(IntegerRows.rowEquation(int_rows, row)) then
        row := -1;
      end if;
    end if;
  end chooseRow;

  function isSplittable
    "rows can be split off array equations and for equations with a scalar or a fixed size array body"
    input Pointer<Equation> eqn_ptr;
    output Boolean b = Equation.isArrayEquation(eqn_ptr) or (Equation.isForEquation(eqn_ptr)
      and (not Equation.isArrayBodyFor(Pointer.access(eqn_ptr)) or Equation.isFixedArrayBodyFor(Pointer.access(eqn_ptr))));
  end isSplittable;

  function splitRows
    "the other rows of a for or array equation and the replaced rows as new equations"
    input Pointer<Equation> eqn_ptr;
    input RowReplacements replaced;
    input Pointer<Integer> idx;
    output list<Pointer<Equation>> eqns;
  protected
    EquationAttributes attr = Equation.getAttributes(Pointer.access(eqn_ptr));
  algorithm
    eqns := Equation.sliceComplement(eqn_ptr, list(Util.tuple21(tpl) for tpl in replaced), idx);
    for tpl in replaced loop
      eqns := Equation.makeAssignment(Util.tuple22(tpl), Expression.REAL(0.0), idx, NBEquation.SIMULATION_STR, Iterator.EMPTY(), attr) :: eqns;
    end for;
  end splitRows;

  function isScalarEquation
    input Pointer<Equation> eqn_ptr;
    output Boolean b;
  algorithm
    b := match Pointer.access(eqn_ptr)
      case Equation.SCALAR_EQUATION() then true;
      else false;
    end match;
  end isScalarEquation;

  function countRow
    input Option<Integer> count;
    output Integer new_count = Util.getOptionOrDefault(count, 0) + 1;
  end countRow;

  function addSplit
    input Option<RowReplacements> splits;
    input tuple<Integer, Expression> split;
    output RowReplacements new_splits = split :: Util.getOptionOrDefault(splits, {});
  end addSplit;

protected
  type CrefLst = list<ComponentRef>;

  uniontype Tuple_Id
    "tuple as key for UnorderedMap"
    record TUPLE_ID
      Pointer<Equation> eq_ptr;
      ComponentRef cref;
    end TUPLE_ID;

    function toString
      input Tuple_Id id;
      output String str;
    algorithm
      str := Equation.toString(Pointer.access(id.eq_ptr));
      str := BVariable.toString(BVariable.getVar(id.cref, sourceInfo())) + str;
    end toString;

    function hash
      "just hashes the id based on its string representation"
      input Tuple_Id id;
      output Integer hash;
    algorithm
      hash := stringHashDjb2(toString(id));
    end hash;

    function isEqual
      input Tuple_Id id1;
      input Tuple_Id id2;
      output Boolean b;
    algorithm
      b := Equation.isEqualPtr(id1.eq_ptr, id2.eq_ptr) and ComponentRef.isEqual(id1.cref, id2.cref);
    end isEqual;
  end Tuple_Id;

  annotation(__OpenModelica_Interface="nbackend");
end NBASSC;

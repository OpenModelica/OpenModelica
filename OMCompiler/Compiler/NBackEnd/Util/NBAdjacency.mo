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
encapsulated package NBAdjacency
"file:        NBAdjacency.mo
 package:     NBAdjacency
 description: This file contains the functions which will create adjacency matrices.
"
public
  // self import
  import Adjacency = NBAdjacency;

protected
  // OF imports
  import Absyn.Path;
  import AbsynUtil;

  // Old Simcode imports
  import OldSimCode = SimCode;

  // NF imports
  import Binding = NFBinding;
  import Call = NFCall;
  import Ceval = NFCeval;
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import NFFunction.Function;
  import FunctionDerivative = NFFunctionDerivative;
  import Record = NFRecord;
  import SimplifyExp = NFSimplifyExp;
  import Statement = NFStatement;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Operator = NFOperator;
  import NFOperator.Op;
  import NFPrefixes.{Variability, Purity};
  import Variable = NFVariable;

  // NB imports
  import Differentiate = NBDifferentiate;
  import NBDifferentiate.{DifferentiationArguments, DifferentiationType};
  import BEquation = NBEquation;
  import NBEquation.{Equation, EquationAttributes, EquationPointer, EquationPointers, Iterator, IfEquationBody, WhenEquationBody, WhenStatement};
  import Solve = NBSolve;
  import BVariable = NBVariable;
  import NBVariable.{VariablePointers, VarData};
  import StrongComponent = NBStrongComponent;
  import Partition = NBPartition;
  import Resizable = NBResizable;

  // Util import
  import Array;
  import BackendUtil = NBBackendUtil;
  import BuiltinSystem = System;
  import BackendDAE = NBackendDAE;
  import NFInstNode.InstNode;
  import Slice = NBSlice;
  import StringUtil;
  import Vector;

public
  constant String VIRTUAL_STR = "$VIRT";
  type MatrixStrictness  = enumeration(LINEAR, MATCHING, DERIVATIVE, SORTING, FULL);

  function strictnessString
    input MatrixStrictness s;
    output String str;
  algorithm
    str := match s
      case MatrixStrictness.LINEAR    then "linear";
      case MatrixStrictness.MATCHING  then "matching";
      case MatrixStrictness.DERIVATIVE then "derivative";
      case MatrixStrictness.SORTING   then "sorting";
      case MatrixStrictness.FULL      then "full";
      else                                 "unknown";
    end match;
  end strictnessString;

  uniontype Mapping
    record MAPPING
      array<Integer> eqn_StA                  "eqn: scal_idx -> arr_idx";
      array<Integer> var_StA                  "var: scal_idx -> arr_idx";
      array<tuple<Integer,Integer>> eqn_AtS   "eqn: arr_idx -> start_idx/length";
      array<tuple<Integer,Integer>> var_AtS   "var: arr_idx -> start_idx/length";
    end MAPPING;

    function toString
      input Mapping mapping;
      output String str;
    protected
      Integer start, size;
    algorithm
      str := StringUtil.headline_4("Equation Index Mapping (ARR) -> START | SIZE");
      for i in 1:arrayLength(mapping.eqn_AtS) loop
        (start, size) := mapping.eqn_AtS[i];
        str := str + "(" + intString(i) + ")\t" + intString(start) + " | " + intString(size) + "\n";
      end for;
      str := str + StringUtil.headline_4("Variable Index Mapping (ARR) -> START | SIZE");
      for i in 1:arrayLength(mapping.var_AtS) loop
        (start, size) := mapping.var_AtS[i];
        str := str + "(" + intString(i) + ")\t" + intString(start) + " | " + intString(size) + "\n";
      end for;
    end toString;

    function empty
      output Mapping mapping = MAPPING(arrayCreate(0, 0), arrayCreate(0, 0),arrayCreate(0, (0,0)),arrayCreate(0, (0,0)));
    end empty;

    function create
      input EquationPointers eqns;
      input VariablePointers vars;
      output Mapping mapping;
    protected
      list<Pointer<Equation>> eqn_lst = EquationPointers.toList(eqns);
      list<Pointer<Variable>> var_lst = VariablePointers.toList(vars);
      array<Integer> eqn_StA, var_StA;
      array<tuple<Integer,Integer>> eqn_AtS, var_AtS;
      Integer eqn_scalar_size, var_scalar_size;
      Integer eqn_idx_scal = 1, eqn_idx_arr = 1, var_idx_scal = 1, var_idx_arr = 1;
    algorithm
      // prepare the mappings
      eqn_scalar_size := sum(Equation.size(eqn, true) for eqn in eqn_lst);
      var_scalar_size := sum(BVariable.size(var, true) for var in var_lst);
      eqn_StA := arrayCreate(eqn_scalar_size, -1);
      var_StA := arrayCreate(var_scalar_size, -1);
      eqn_AtS := arrayCreate(EquationPointers.size(eqns), (-1, -1));
      var_AtS := arrayCreate(VariablePointers.size(vars), (-1, -1));

      // fill the arrays
      (eqn_StA, var_StA, eqn_AtS, var_AtS) := fill_(eqn_StA, var_StA, eqn_AtS, var_AtS, eqn_lst, var_lst, eqn_idx_scal, eqn_idx_arr, var_idx_scal, var_idx_arr);

      // compile mapping
      mapping := MAPPING(eqn_StA, var_StA, eqn_AtS, var_AtS);
    end create;

    function expand
      input output Mapping mapping;
      input list<Pointer<Equation>> eqn_lst;
      input list<Pointer<Variable>> var_lst;
    protected
      array<Integer> eqn_StA, var_StA;
      array<tuple<Integer,Integer>> eqn_AtS, var_AtS;
      Integer eqn_scalar_size, var_scalar_size;
      Integer neqn_scal = sum(Equation.size(eqn, true) for eqn in eqn_lst);
      Integer nvar_scal = sum(BVariable.size(var, true) for var in var_lst);
      Integer neqn_arr = listLength(eqn_lst);
      Integer nvar_arr = listLength(var_lst);
      Integer eqn_idx_scal = arrayLength(mapping.eqn_StA) + 1, eqn_idx_arr = arrayLength(mapping.eqn_AtS) + 1;
      Integer var_idx_scal = arrayLength(mapping.var_StA) + 1, var_idx_arr = arrayLength(mapping.var_AtS) + 1;
    algorithm

      // copy all data
      eqn_StA := Array.expandToSize(eqn_idx_scal - 1 + neqn_scal, mapping.eqn_StA, -1);
      var_StA := Array.expandToSize(var_idx_scal - 1 + nvar_scal, mapping.var_StA, -1);
      eqn_AtS := Array.expandToSize(eqn_idx_arr - 1 + neqn_arr, mapping.eqn_AtS, (-1, -1));
      var_AtS := Array.expandToSize(var_idx_arr - 1 + nvar_arr, mapping.var_AtS, (-1, -1));

      // fill the new sections
      (eqn_StA, var_StA, eqn_AtS, var_AtS) := fill_(eqn_StA, var_StA, eqn_AtS, var_AtS, eqn_lst, var_lst, eqn_idx_scal, eqn_idx_arr, var_idx_scal, var_idx_arr);

      // compile mapping
      mapping := MAPPING(eqn_StA, var_StA, eqn_AtS, var_AtS);
    end expand;

    function getEqnScalIndices
      input Integer arr_idx;
      input Mapping mapping;
      input Boolean reverse = false;
      output list<Integer> scal_indices;
    protected
      Integer start, length;
    algorithm
      (start, length) := mapping.eqn_AtS[arr_idx];
      scal_indices := if reverse then
        List.intRange2(start + length - 1, start) else
        List.intRange2(start, start + length - 1);
    end getEqnScalIndices;

    function getVarScalIndices
      input Integer arr_idx;
      input Mapping mapping;
      input list<Subscript> subs;
      input list<Dimension> dims;
      input Boolean reverse = false;
      output list<Integer> scal_indices;
    protected
      Integer start, length;
      function subscriptedIndices
        input Integer start;
        input Integer length;
        input list<Integer> slice;
        output list<Integer> scal_indices;
      algorithm
        if listEmpty(slice) then
          scal_indices := List.intRange2(start, start + length - 1);
        else
          scal_indices := {};
          for pos in listReverse(List.sortedUnique(List.sort(slice, intGt), intEq)) loop
            if pos < 1 or pos > length then
              fail();
            end if;
            scal_indices := start + pos - 1 :: scal_indices;
          end for;
        end if;
      end subscriptedIndices;
    algorithm
      (start, length) := mapping.var_AtS[arr_idx];

      scal_indices := match subs
        local
          Subscript sub;
          list<list<Subscript>> subs_lst;
          list<Integer> slice = {}, dim_sizes, values;
          Integer index;

        // no subscripts -> create full index list
        case {} then subscriptedIndices(start, length, {});

        // all subscripts are whole -> create full index list
        case _ guard(List.all(subs, Subscript.isWhole)) then subscriptedIndices(start, length, {});

        // one element
        case {sub as Subscript.INDEX()} algorithm
          index := Subscript.toInteger(sub);
          true := index >= 1 and index <= length;
        then {start + index - 1};

        // only one subscript -> apply simple rule
        case {sub} algorithm
          slice := Subscript.toIndexList(sub, length);
        then subscriptedIndices(start, length, slice);

        // multiple subscripts -> apply location to index mapping rules
        case _ algorithm
          subs_lst  := Subscript.scalarizeList(subs, dims, true);
          subs_lst  := List.combination(subs_lst);
          dim_sizes := list(Dimension.size(dim) for dim in dims);
          for sub_lst in listReverse(subs_lst) loop
            values  := list(Subscript.toInteger(s) for s in sub_lst);
            slice   := Slice.locationToIndex(dim_sizes, values, start) :: slice;
          end for;
        then slice;

        else fail();
      end match;

      if reverse then
        scal_indices := listReverse(scal_indices);
      end if;
    end getVarScalIndices;

  protected
    function fill_
      input output array<Integer> eqn_StA;
      input output array<Integer> var_StA;
      input output array<tuple<Integer,Integer>> eqn_AtS;
      input output array<tuple<Integer,Integer>> var_AtS;
      input list<Pointer<Equation>> eqn_lst;
      input list<Pointer<Variable>> var_lst;
      input Integer eqn_idx_scal_start;
      input Integer eqn_idx_arr_start;
      input Integer var_idx_scal_start;
      input Integer var_idx_arr_start;
    protected
      Integer size;
      Integer eqn_idx_scal = eqn_idx_scal_start;
      Integer eqn_idx_arr = eqn_idx_arr_start;
      Integer var_idx_scal = var_idx_scal_start;
      Integer var_idx_arr= var_idx_arr_start;
    algorithm
      // fill equation mapping
      for eqn_ptr in eqn_lst loop
        size := Equation.size(eqn_ptr, true);
        eqn_AtS[eqn_idx_arr] := (eqn_idx_scal, size);
        for i in eqn_idx_scal:eqn_idx_scal+size-1 loop
          eqn_StA[i] := eqn_idx_arr;
        end for;
        eqn_idx_scal := eqn_idx_scal + size;
        eqn_idx_arr := eqn_idx_arr + 1;
      end for;
      // fill variable mapping
      for var_ptr in var_lst loop
        size := BVariable.size(var_ptr, true);
        var_AtS[var_idx_arr] := (var_idx_scal, size);
        for i in var_idx_scal:var_idx_scal+size-1 loop
          var_StA[i] := var_idx_arr;
        end for;
        var_idx_scal := var_idx_scal + size;
        var_idx_arr := var_idx_arr + 1;
      end for;
    end fill_;
  end Mapping;

  uniontype Mode
    record MODE
      "most of the time this will only have one cref. if there are multiple crefs
      representing the same variable its a multi mode and the equation needs to
      be split when solved for it"
      ComponentRef eqn_name     "the equation name";
      list<ComponentRef> crefs  "the cref(s) to solve for";
      Boolean scalarize         "true if the equation needs to be scalarized to find the cref to solve for";
    end MODE;

    function toString
      input Mode mode;
      output String str = "[eqn: " + ComponentRef.toString(mode.eqn_name) + ", crefs: " + List.toString(mode.crefs, ComponentRef.toString) + ", scal: " + boolString(mode.scalarize) + "]";
    end toString;

    function hash
      input Mode mode;
      output Integer hash = ComponentRef.hash(mode.eqn_name);
    end hash;

    function isEqual
      input Mode mode1;
      input Mode mode2;
      output Boolean b = ComponentRef.isEqual(mode1.eqn_name, mode2.eqn_name) and mode1.scalarize == mode2.scalarize
        and List.isEqualOnTrue(mode1.crefs, mode2.crefs, ComponentRef.isEqual);
    end isEqual;

    function create
      input ComponentRef eqn_name;
      input list<ComponentRef> crefs;
      input Boolean scalarize;
      output Mode mode = MODE(eqn_name, list(ComponentRef.simplifySubscripts(cref) for cref in crefs), scalarize);
    end create;

    function merge
      input Mode mode1;
      input Mode mode2;
      output Mode oMode = MODE(mode1.eqn_name, listAppend(mode1.crefs, mode2.crefs), mode1.scalarize or mode2.scalarize);
    end merge;

  end Mode;

  type ModeTable = Vector<Mode>
    "the distinct causalization modes. a matrix entry refers to one by its index
    in here (0 for none), kept in the matrix payload instead of in a map keyed
    on the (equation, variable) pair.";

  package Modes
    function new
      output ModeTable modes = Vector.new<Mode>(0);
    end new;

    function add
      input ModeTable modes;
      input Mode mode;
      output Integer id;
    algorithm
      Vector.push(modes, mode);
      id := Vector.size(modes);
    end add;

    function get
      "the mode of the (eqn, var) entry. duplicate entries are merged the way
      UnorderedMap.addMerge did, newest first, which is the row order."
      input ModeTable modes;
      input IntMatrix m;
      input array<Integer> data;
      input array<Integer> ids;
      input Integer eqn;
      input Integer var;
      output Option<Mode> res = NONE();
    protected
      array<Integer> pstart = IntMatrix.pieceStarts(m);
      array<Integer> plen = IntMatrix.pieceLengths(m);
      Mode mode;
    algorithm
      for p in m.first[eqn]:m.first[eqn] + m.pieces[eqn] - 1 loop
        for k in pstart[p]:pstart[p] + plen[p] - 1 loop
          if data[k] == var and ids[k] > 0 then
            mode := Vector.getNoBounds(modes, ids[k]);
            res := match res
              local Mode acc;
              case SOME(acc) then SOME(Mode.merge(acc, mode));
              else SOME(mode);
            end match;
          end if;
        end for;
      end for;
    end get;
  end Modes;

  uniontype IntMatrix
    "Adjacency rows stored flat in one append-only integer buffer. A row is a
    list of pieces, every piece is a range of the buffer. Rows can share
    sections: pieces of different rows that point to the same range (e.g. all
    rows of an algorithm depend on the same variables, which are stored once).
    Nothing in here is a pointer, so the collector does not have to walk the
    nonzeros. aux carries one extra integer per entry (the causalization mode id
    of the normal matrix), and is empty where it is not used.

    The entries of a row are numbered 1 .. rowLength(m, row) over its pieces in
    order (position), see get/dataIndex."

    record INT_MATRIX
      array<Integer> first    "row -> index of its first piece";
      array<Integer> pieces   "row -> number of pieces";
      Vector<Integer> pstart  "piece -> 1-based index of its first entry in data";
      Vector<Integer> plen    "piece -> number of entries";
      Vector<Integer> data    "entry buffer, only appended to";
      Vector<Integer> aux     "payload parallel to data, empty if unused";
    end INT_MATRIX;

    uniontype Builder
      "The matrix is filled by collecting (row, entry) pairs in any order and
      references from rows to sections that are stored once; fromBuilder() then
      groups them by row in one counting sort. Every row gets its own entries as
      first piece, followed by its sections, the latest added first."
      record BUILDER
        Vector<Integer> pairs     "(row, entry) pairs";
        Vector<Integer> aux       "payload of the pairs";
        Boolean hasAux;
        Vector<Integer> refs      "(row, section) pairs";
        Vector<Integer> sec_start "section -> 1-based index of its first entry in sec_data";
        Vector<Integer> sec_len   "section -> number of entries";
        Vector<Integer> sec_data  "entries of all sections";
        Vector<Integer> sec_aux   "payload of the section entries";
      end BUILDER;
    end Builder;

    uniontype CopyMap
      "the ranges of one matrix already copied into another one, so that rows
      that share a section in the source share it in the target as well"
      record COPY_MAP
        array<Integer> target "source range start -> target range start, 0 if not copied";
        array<Integer> length "source range start -> length of the copied range";
      end COPY_MAP;
    end CopyMap;

    function new
      input Integer rows;
      output IntMatrix m = INT_MATRIX(arrayCreate(rows, 1), arrayCreate(rows, 0),
        Vector.new<Integer>(0), Vector.new<Integer>(0), Vector.new<Integer>(0), Vector.new<Integer>(0));
    end new;

    function rows
      input IntMatrix m;
      output Integer n = arrayLength(m.first);
    end rows;

    function rowLength
      "number of entries of the row over all its pieces"
      input IntMatrix m;
      input Integer row;
      output Integer n = 0;
    protected
      array<Integer> plen = Vector.rawArray(m.plen);
    algorithm
      for p in m.first[row]:m.first[row] + m.pieces[row] - 1 loop
        n := n + plen[p];
      end for;
    end rowLength;

    function nonZeroCount
      "number of entries, shared sections counted once per row"
      input IntMatrix m;
      output Integer count = 0;
    protected
      array<Integer> plen = Vector.rawArray(m.plen);
    algorithm
      for r in 1:arrayLength(m.first) loop
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          count := count + plen[p];
        end for;
      end for;
    end nonZeroCount;

    function storedCount
      "number of entries actually stored, shared sections counted once"
      input IntMatrix m;
      output Integer count = Vector.size(m.data);
    end storedCount;

    function pieceCount
      input IntMatrix m;
      output Integer count = Vector.size(m.pstart);
    end pieceCount;

    function entries
      "the raw entry buffer, indexed by the pieces (see pieceStarts/pieceLengths).
      invalidated by anything that adds entries"
      input IntMatrix m;
      output array<Integer> data = Vector.rawArray(m.data);
    end entries;

    function payload
      input IntMatrix m;
      output array<Integer> aux = Vector.rawArray(m.aux);
    end payload;

    function pieceStarts
      "piece -> first entry in the raw entry buffer. invalidated by anything
      that adds pieces"
      input IntMatrix m;
      output array<Integer> pstart = Vector.rawArray(m.pstart);
    end pieceStarts;

    function pieceLengths
      input IntMatrix m;
      output array<Integer> plen = Vector.rawArray(m.plen);
    end pieceLengths;

    function pieceBegin
      "index of the first entry of the piece in the entry buffer"
      input IntMatrix m;
      input Integer piece;
      output Integer k = Vector.getNoBounds(m.pstart, piece);
    end pieceBegin;

    function pieceEnd
      "index of the last entry of the piece in the entry buffer"
      input IntMatrix m;
      input Integer piece;
      output Integer k = Vector.getNoBounds(m.pstart, piece) + Vector.getNoBounds(m.plen, piece) - 1;
    end pieceEnd;

    function dataIndex
      "the index in the entry buffer of the entry at position pos (1-based) of
      the row, -1 if the row has less entries"
      input IntMatrix m;
      input Integer row;
      input Integer pos;
      output Integer index = -1;
    protected
      array<Integer> pstart = Vector.rawArray(m.pstart);
      array<Integer> plen = Vector.rawArray(m.plen);
      Integer k = pos;
    algorithm
      for p in m.first[row]:m.first[row] + m.pieces[row] - 1 loop
        if k <= plen[p] then
          index := pstart[p] + k - 1;
          break;
        end if;
        k := k - plen[p];
      end for;
    end dataIndex;

    function get
      "the entry at position pos (1-based) of the row"
      input IntMatrix m;
      input Integer row;
      input Integer pos;
      output Integer value = Vector.getNoBounds(m.data, dataIndex(m, row, pos));
    end get;

    function rowContains
      "the row has the entry value"
      input IntMatrix m;
      input Integer row;
      input Integer value;
      output Boolean b = false;
    protected
      array<Integer> data = Vector.rawArray(m.data);
      array<Integer> pstart = Vector.rawArray(m.pstart);
      array<Integer> plen = Vector.rawArray(m.plen);
    algorithm
      for p in m.first[row]:m.first[row] + m.pieces[row] - 1 loop
        for k in pstart[p]:pstart[p] + plen[p] - 1 loop
          if data[k] == value then
            b := true;
            return;
          end if;
        end for;
      end for;
    end rowContains;

    function toList
      input IntMatrix m;
      input Integer row;
      output list<Integer> lst = {};
    protected
      array<Integer> data = Vector.rawArray(m.data);
      array<Integer> pstart = Vector.rawArray(m.pstart);
      array<Integer> plen = Vector.rawArray(m.plen);
    algorithm
      for p in m.first[row] + m.pieces[row] - 1:-1:m.first[row] loop
        for k in pstart[p] + plen[p] - 1:-1:pstart[p] loop
          lst := data[k] :: lst;
        end for;
      end for;
    end toList;

    function toPayloadList
      "the entries of the row with their payload"
      input IntMatrix m;
      input Integer row;
      output list<tuple<Integer, Integer>> lst = {};
    protected
      array<Integer> data = Vector.rawArray(m.data);
      array<Integer> aux = Vector.rawArray(m.aux);
      array<Integer> pstart = Vector.rawArray(m.pstart);
      array<Integer> plen = Vector.rawArray(m.plen);
    algorithm
      for p in m.first[row] + m.pieces[row] - 1:-1:m.first[row] loop
        for k in pstart[p] + plen[p] - 1:-1:pstart[p] loop
          lst := (data[k], aux[k]) :: lst;
        end for;
      end for;
    end toPayloadList;

    function setRow
      "replaces a row by appending its new entries to the buffer. the payload,
      if any, is not maintained"
      input IntMatrix m;
      input Integer row;
      input list<Integer> values;
    protected
      Integer n = listLength(values);
    algorithm
      if n > 0 then
        addPiece(m, row, Vector.size(m.data) + 1, n);
        for v in values loop
          Vector.push(m.data, v);
        end for;
      else
        arrayUpdate(m.pieces, row, 0);
      end if;
    end setRow;

    function setRowFromArray
      "setRow with the first n entries of values"
      input IntMatrix m;
      input Integer row;
      input array<Integer> values;
      input Integer n;
    algorithm
      if n > 0 then
        addPiece(m, row, Vector.size(m.data) + 1, n);
        for i in 1:n loop
          Vector.push(m.data, values[i]);
        end for;
      else
        arrayUpdate(m.pieces, row, 0);
      end if;
    end setRowFromArray;

    function reserveData
      "makes room for extra more entries so that adding them does not grow the buffer"
      input IntMatrix m;
      input Integer extra;
      input Boolean withAux = false;
    algorithm
      Vector.reserve(m.data, Vector.size(m.data) + extra);
      if withAux then
        Vector.reserve(m.aux, Vector.size(m.aux) + extra);
      end if;
    end reserveData;

    function clearRow
      input IntMatrix m;
      input Integer row;
    algorithm
      arrayUpdate(m.pieces, row, 0);
    end clearRow;

    function newCopyMap
      "a copy map for copying rows out of from"
      input IntMatrix from;
      output CopyMap map = COPY_MAP(arrayCreate(Vector.size(from.data) + 1, 0), arrayCreate(Vector.size(from.data) + 1, 0));
    end newCopyMap;

    function copyRow
      "appends row src of `from` (whose buffer must be given) as row dst of m.
      Ranges that were copied before with the same map are shared, not copied again."
      input IntMatrix from;
      input Integer src;
      input array<Integer> from_data;
      input array<Integer> from_aux;
      input IntMatrix m;
      input Integer dst;
      input CopyMap map;
    protected
      array<Integer> pstart = Vector.rawArray(from.pstart);
      array<Integer> plen = Vector.rawArray(from.plen);
      Boolean aux = arrayLength(from_aux) > 0;
      Integer ps, pl, target, n = 0;
    algorithm
      arrayUpdate(m.first, dst, Vector.size(m.pstart) + 1);
      for p in from.first[src]:from.first[src] + from.pieces[src] - 1 loop
        ps := pstart[p];
        pl := plen[p];
        if pl > 0 then
          if map.target[ps] > 0 and map.length[ps] == pl then
            target := map.target[ps];
          else
            target := Vector.size(m.data) + 1;
            for k in ps:ps + pl - 1 loop
              Vector.push(m.data, from_data[k]);
              if aux then
                Vector.push(m.aux, from_aux[k]);
              end if;
            end for;
            if map.target[ps] == 0 then
              arrayUpdate(map.target, ps, target);
              arrayUpdate(map.length, ps, pl);
            end if;
          end if;
          Vector.push(m.pstart, target);
          Vector.push(m.plen, pl);
          n := n + 1;
        end if;
      end for;
      arrayUpdate(m.pieces, dst, n);
    end copyRow;

    function expandRows
      input output IntMatrix m;
      input Integer shift;
    algorithm
      if shift > 0 then
        m := INT_MATRIX(Array.expandToSize(arrayLength(m.first) + shift, m.first, 1),
                        Array.expandToSize(arrayLength(m.pieces) + shift, m.pieces, 0),
                        m.pstart, m.plen, m.data, m.aux);
      end if;
    end expandRows;

    function transpose
      "transposes the matrix, dropping any payload. a negative entry -v means
      that row occurs negated in column v. the own entries of each result row come
      out descending, matching what List.sort(.., intLt) produced before.
      A section shared by the rows R becomes a section R shared by the result
      rows of its entries (-R for its negated entries), so sharing survives.
      slack reserves buffer space for rows that are merged in afterwards."
      input IntMatrix m;
      input Integer size "number of rows of the result (does not have to be square!)";
      input Integer slack = 0;
      output IntMatrix mT;
    protected
      array<Integer> data = Vector.rawArray(m.data);
      array<Integer> pstart = Vector.rawArray(m.pstart);
      array<Integer> plen = Vector.rawArray(m.plen);
      Integer n = arrayLength(m.first), stored = Vector.size(m.data);
      // shared ranges: length of the first piece seen at a start, and how many rows use it
      array<Integer> key_len = arrayCreate(stored + 1, -1);
      array<Integer> key_cnt = arrayCreate(stored + 1, 0);
      array<list<Integer>> key_rows;
      array<Integer> start, len, own_start, out, tfirst, tpieces, tps, tpl, sec_pos, sec_neg;
      list<Integer> shared = {};
      Integer nnz = 0, idx, pos, ps, pl, total, npieces = 0, sec_total = 0, r2, cur;
      Boolean negated = false;
    algorithm
      // 1. find the ranges shared by more than one row
      for r in 1:n loop
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          ps := pstart[p];
          pl := plen[p];
          if pl > 0 then
            if key_len[ps] == -1 then
              arrayUpdate(key_len, ps, pl);
            end if;
            if key_len[ps] == pl then
              arrayUpdate(key_cnt, ps, key_cnt[ps] + 1);
              if key_cnt[ps] == 2 then
                shared := ps :: shared;
              end if;
            end if;
          end if;
        end for;
      end for;
      shared := List.sort(shared, intGt);

      // 2. count the own entries per result row
      start := arrayCreate(size, 1);
      len   := arrayCreate(size, 0);
      for r in 1:n loop
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          if not isShared(pstart[p], plen[p], key_len, key_cnt) then
            for k in pstart[p]:pstart[p] + plen[p] - 1 loop
              idx := intAbs(data[k]);
              if idx > 0 and idx <= size then
                arrayUpdate(len, idx, len[idx] + 1);
                nnz := nnz + 1;
                negated := negated or data[k] < 0;
              else
                Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for variable index " + intString(data[k]) + ".
                  The variables have to be dense (without empty spaces) for this to work!"});
              end if;
            end for;
          end if;
        end for;
      end for;

      // 3. the rows of every shared range and the number of result pieces
      key_rows := arrayCreate(if listEmpty(shared) then 0 else stored + 1, {});
      if not listEmpty(shared) then
        for r in n:-1:1 loop
          for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
            if isShared(pstart[p], plen[p], key_len, key_cnt) then
              arrayUpdate(key_rows, pstart[p], r :: key_rows[pstart[p]]);
            end if;
          end for;
        end for;
      end if;
      tpieces := arrayCreate(size, 0);
      for c in 1:size loop
        if len[c] > 0 then
          arrayUpdate(tpieces, c, 1);
        end if;
      end for;
      sec_pos := arrayCreate(if listEmpty(shared) then 0 else stored + 1, 0);
      sec_neg := arrayCreate(if listEmpty(shared) then 0 else stored + 1, 0);
      for s in shared loop
        for k in s:s + key_len[s] - 1 loop
          idx := intAbs(data[k]);
          if idx > 0 and idx <= size then
            arrayUpdate(tpieces, idx, tpieces[idx] + 1);
            if data[k] > 0 then
              arrayUpdate(sec_pos, s, 1);
            else
              arrayUpdate(sec_neg, s, 1);
            end if;
          else
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for variable index " + intString(data[k]) + ".
              The variables have to be dense (without empty spaces) for this to work!"});
          end if;
        end for;
        sec_total := sec_total + (sec_pos[s] + sec_neg[s]) * listLength(key_rows[s]);
      end for;

      // 4. scatter the own entries, using start as the cursor and winding it back afterwards
      pos := 1;
      for c in 1:size loop
        arrayUpdate(start, c, pos);
        pos := pos + len[c];
      end for;
      total := nnz + sec_total;
      out := arrayCreate(total + slack, 0);
      // positive entries first, rows descending
      for r in n:-1:1 loop
        for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
          if not isShared(pstart[p], plen[p], key_len, key_cnt) then
            for k in pstart[p]:pstart[p] + plen[p] - 1 loop
              idx := data[k];
              if idx > 0 and idx <= size then
                arrayUpdate(out, start[idx], r);
                arrayUpdate(start, idx, start[idx] + 1);
              end if;
            end for;
          end if;
        end for;
      end for;
      // then the negated ones, rows ascending so that -row descends
      if negated then
        for r in 1:n loop
          for p in m.first[r]:m.first[r] + m.pieces[r] - 1 loop
            if not isShared(pstart[p], plen[p], key_len, key_cnt) then
              for k in pstart[p]:pstart[p] + plen[p] - 1 loop
                idx := data[k];
                if idx < 0 and -idx <= size then
                  arrayUpdate(out, start[-idx], -r);
                  arrayUpdate(start, -idx, start[-idx] + 1);
                end if;
              end for;
            end if;
          end for;
        end for;
      end if;
      for c in 1:size loop
        arrayUpdate(start, c, start[c] - len[c]);
      end for;

      // 5. the transposed sections: rows descending, negated rows ascending so that -row descends
      cur := nnz + 1;
      for s in shared loop
        if sec_pos[s] > 0 then
          arrayUpdate(sec_pos, s, cur);
          for r in listReverse(key_rows[s]) loop
            arrayUpdate(out, cur, r);
            cur := cur + 1;
          end for;
        end if;
        if sec_neg[s] > 0 then
          arrayUpdate(sec_neg, s, cur);
          for r in key_rows[s] loop
            arrayUpdate(out, cur, -r);
            cur := cur + 1;
          end for;
        end if;
      end for;

      // 6. the pieces: own entries first, then the sections in order of their start
      tfirst := arrayCreate(size, 1);
      for c in 1:size loop
        arrayUpdate(tfirst, c, npieces + 1);
        npieces := npieces + tpieces[c];
      end for;
      tps := arrayCreate(npieces, 0);
      tpl := arrayCreate(npieces, 0);
      for c in 1:size loop
        arrayUpdate(tpieces, c, 0);
        if len[c] > 0 then
          arrayUpdate(tps, tfirst[c], start[c]);
          arrayUpdate(tpl, tfirst[c], len[c]);
          arrayUpdate(tpieces, c, 1);
        end if;
      end for;
      for s in shared loop
        r2 := listLength(key_rows[s]);
        for k in s:s + key_len[s] - 1 loop
          idx := intAbs(data[k]);
          if idx > 0 and idx <= size then
            pos := tfirst[idx] + tpieces[idx];
            arrayUpdate(tps, pos, if data[k] > 0 then sec_pos[s] else sec_neg[s]);
            arrayUpdate(tpl, pos, r2);
            arrayUpdate(tpieces, idx, tpieces[idx] + 1);
          end if;
        end for;
      end for;

      mT := INT_MATRIX(tfirst, tpieces, Vector.fromArrayNoCopy(tps, npieces), Vector.fromArrayNoCopy(tpl, npieces),
                       Vector.fromArrayNoCopy(out, total), Vector.new<Integer>(0));
    end transpose;

    function newBuilder
      input Integer capacity = 0;
      input Boolean withAux = false;
      output Builder b = Builder.BUILDER(Vector.new<Integer>(2 * capacity),
                                         Vector.new<Integer>(if withAux then capacity else 0), withAux,
                                         Vector.new<Integer>(0), Vector.new<Integer>(0), Vector.new<Integer>(0),
                                         Vector.new<Integer>(0), Vector.new<Integer>(0));
    end newBuilder;

    function builderAdd
      input Builder b;
      input Integer row;
      input Integer value;
    algorithm
      Vector.push(b.pairs, row);
      Vector.push(b.pairs, value);
    end builderAdd;

    function builderAddAux
      input Builder b;
      input Integer row;
      input Integer value;
      input Integer aux;
    algorithm
      Vector.push(b.pairs, row);
      Vector.push(b.pairs, value);
      Vector.push(b.aux, aux);
    end builderAddAux;

    function builderAddList
      "adds a whole row front, keeping the order of the list"
      input Builder b;
      input Integer row;
      input list<Integer> values;
      input Integer aux = 0;
    algorithm
      for v in listReverse(values) loop
        Vector.push(b.pairs, row);
        Vector.push(b.pairs, v);
        if b.hasAux then
          Vector.push(b.aux, aux);
        end if;
      end for;
    end builderAddList;

    function builderSection
      "stores a section once, rows refer to it with builderAddSection"
      input Builder b;
      input list<Integer> values;
      input Integer aux = 0;
      output Integer section;
    algorithm
      Vector.push(b.sec_start, Vector.size(b.sec_data) + 1);
      Vector.push(b.sec_len, listLength(values));
      for v in values loop
        Vector.push(b.sec_data, v);
        if b.hasAux then
          Vector.push(b.sec_aux, aux);
        end if;
      end for;
      section := Vector.size(b.sec_start);
    end builderSection;

    function builderAddSection
      "adds the section to the row"
      input Builder b;
      input Integer row;
      input Integer section;
    algorithm
      Vector.push(b.refs, row);
      Vector.push(b.refs, section);
    end builderAddSection;

    function builderAddRowOf
      "adds the pieces of row src of m to row dst as sections, ranges that were
      added before (see seen, indexed by the start of the range) are shared"
      input Builder b;
      input Integer dst;
      input IntMatrix m;
      input Integer src;
      input array<Integer> seen "range start -> section, 0 if not added";
    protected
      array<Integer> data = Vector.rawArray(m.data);
      array<Integer> aux = Vector.rawArray(m.aux);
      array<Integer> pstart = Vector.rawArray(m.pstart);
      array<Integer> plen = Vector.rawArray(m.plen);
      Boolean has_aux = arrayLength(aux) > 0;
      Integer ps, pl, sec;
    algorithm
      // latest added first: add the pieces back to front
      for p in m.first[src] + m.pieces[src] - 1:-1:m.first[src] loop
        ps := pstart[p];
        pl := plen[p];
        if pl > 0 then
          sec := seen[ps];
          if sec == 0 or Vector.getNoBounds(b.sec_len, sec) <> pl then
            Vector.push(b.sec_start, Vector.size(b.sec_data) + 1);
            Vector.push(b.sec_len, pl);
            for k in ps:ps + pl - 1 loop
              Vector.push(b.sec_data, data[k]);
              if b.hasAux then
                Vector.push(b.sec_aux, if has_aux then aux[k] else 0);
              end if;
            end for;
            sec := Vector.size(b.sec_start);
            if seen[ps] == 0 then
              arrayUpdate(seen, ps, sec);
            end if;
          end if;
          builderAddSection(b, dst, sec);
        end if;
      end for;
    end builderAddRowOf;

    function toBuilder
      "seeds a builder with the rows of an existing matrix as sections, so that
      fromBuilder puts them back in the same order and keeps shared sections shared"
      input IntMatrix m;
      input Integer capacity = 0;
      input Boolean withAux = false;
      output Builder b;
    protected
      array<Integer> seen = arrayCreate(Vector.size(m.data) + 1, 0);
    algorithm
      b := newBuilder(capacity, withAux);
      for r in 1:arrayLength(m.first) loop
        builderAddRowOf(b, r, m, r, seen);
      end for;
    end toBuilder;

    function fromBuilder
      "groups the collected pairs by row. entries were prepended to their row
      before, so the pairs are distributed back to front. The own entries of a
      row are its first piece, its sections follow, the latest added first."
      input Builder b;
      input Integer rows;
      output IntMatrix m;
    protected
      array<Integer> raw = Vector.rawArray(b.pairs);
      array<Integer> raux = Vector.rawArray(b.aux);
      array<Integer> refs = Vector.rawArray(b.refs);
      array<Integer> sec_start = Vector.rawArray(b.sec_start);
      array<Integer> sec_len = Vector.rawArray(b.sec_len);
      array<Integer> sec_data = Vector.rawArray(b.sec_data);
      array<Integer> sec_aux = Vector.rawArray(b.sec_aux);
      array<Integer> start, len, out, aout, first, pieces, ps, pl;
      Integer n = intDiv(Vector.size(b.pairs), 2), nref = intDiv(Vector.size(b.refs), 2);
      Integer nsec = Vector.size(b.sec_data), r, pos = 1, p, npieces = 0;
    algorithm
      start  := arrayCreate(rows, 1);
      len    := arrayCreate(rows, 0);
      pieces := arrayCreate(rows, 0);

      for i in 1:n loop
        r := raw[2*i - 1];
        arrayUpdate(len, r, len[r] + 1);
      end for;

      for i in 1:rows loop
        arrayUpdate(start, i, pos);
        pos := pos + len[i];
      end for;

      // own entries, then the sections behind them
      out  := arrayCreate(n + nsec, 0);
      aout := arrayCreate(if b.hasAux then n + nsec else 0, 0);

      // scatter, using start as the cursor and winding it back afterwards
      for i in n:-1:1 loop
        r := raw[2*i - 1];
        p := start[r];
        arrayUpdate(out, p, raw[2*i]);
        if b.hasAux then
          arrayUpdate(aout, p, raux[i]);
        end if;
        arrayUpdate(start, r, p + 1);
      end for;

      for i in 1:rows loop
        arrayUpdate(start, i, start[i] - len[i]);
      end for;

      for k in 1:nsec loop
        arrayUpdate(out, n + k, sec_data[k]);
        if b.hasAux then
          arrayUpdate(aout, n + k, sec_aux[k]);
        end if;
      end for;

      // pieces: the own entries, then the sections, the latest added first
      for i in 1:rows loop
        if len[i] > 0 then
          arrayUpdate(pieces, i, 1);
        end if;
      end for;
      for i in 1:nref loop
        r := refs[2*i - 1];
        arrayUpdate(pieces, r, pieces[r] + 1);
      end for;
      first := arrayCreate(rows, 1);
      for i in 1:rows loop
        arrayUpdate(first, i, npieces + 1);
        npieces := npieces + pieces[i];
      end for;
      ps := arrayCreate(npieces, 0);
      pl := arrayCreate(npieces, 0);
      for i in 1:rows loop
        arrayUpdate(pieces, i, 0);
        if len[i] > 0 then
          arrayUpdate(ps, first[i], start[i]);
          arrayUpdate(pl, first[i], len[i]);
          arrayUpdate(pieces, i, 1);
        end if;
      end for;
      for i in nref:-1:1 loop
        r := refs[2*i - 1];
        p := first[r] + pieces[r];
        arrayUpdate(ps, p, n + sec_start[refs[2*i]]);
        arrayUpdate(pl, p, sec_len[refs[2*i]]);
        arrayUpdate(pieces, r, pieces[r] + 1);
      end for;

      m := INT_MATRIX(first, pieces, Vector.fromArrayNoCopy(ps, npieces), Vector.fromArrayNoCopy(pl, npieces),
                      Vector.fromArrayNoCopy(out, n + nsec), Vector.fromArrayNoCopy(aout, arrayLength(aout)));
    end fromBuilder;

    function toString
      input IntMatrix m;
      output String str = "";
    protected
      Integer skip = stringLength(intString(arrayLength(m.first))) + 1;
      String tmp;
    algorithm
      for row in 1:arrayLength(m.first) loop
        tmp := intString(row);
        str := str + "\t(" + tmp + ")" + StringUtil.repeat(" ", skip - stringLength(tmp)) + List.toString(toList(m, row), intString) + "\n";
      end for;
    end toString;

  protected
    function addPiece
      "appends a piece to the pieces buffer and makes it the only piece of the row"
      input IntMatrix m;
      input Integer row;
      input Integer ps;
      input Integer pl;
    algorithm
      arrayUpdate(m.first, row, Vector.size(m.pstart) + 1);
      arrayUpdate(m.pieces, row, 1);
      Vector.push(m.pstart, ps);
      Vector.push(m.plen, pl);
    end addPiece;

    function isShared
      input Integer ps;
      input Integer pl;
      input array<Integer> key_len;
      input array<Integer> key_cnt;
      output Boolean b = pl > 0 and key_len[ps] == pl and key_cnt[ps] > 1;
    end isShared;
  end IntMatrix;

  uniontype Matrix
    "used to store adjacency information for the bipartite graph representing the system of equations and variables
    you have to create it in this specific order: EMPTY->FULL->FINAL(LINEAR)->FINAL->(MATCHING)->FINAL(SORTING)
    and store the FULL for further use."

    record EMPTY "placeholder for empty matrices, just stores intended strictness"
      MatrixStrictness st;
    end EMPTY;

    record FULL "contains all information needed. create specific final matrices from this"
      array<ComponentRef> equation_names;
      array<UnorderedSet<ComponentRef>> occurrences;
      array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      array<UnorderedMap<ComponentRef, Solvability>> solvabilities;
      array<UnorderedSet<ComponentRef>> repetitions;
      Mapping mapping;
    end FULL;

    record FINAL "specific final matrix, defined by its strictness"
      IntMatrix m                         "eqn -> vars";
      IntMatrix mT                        "var -> eqns";
      Mapping mapping                     "index mapping scalar <-> array";
      ModeTable modes                     "array reconstruction information";
      MatrixStrictness st                 "strictness with which it was created";
    end FINAL;

    record SPARSITY "contains sparsity information to create sparsity patterns for jacobians"
      array<ComponentRef> equation_names;
      array<Iterator> equation_iterators;
      array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      array<UnorderedSet<ComponentRef>> repetitions;
      array<list<ComponentRef>> solved_crefs;
      list<LoopMembers> loops "the virtual elements of each algebraic loop, see sparsityVirtualCref";
    end SPARSITY;

    function createFull
      input VariablePointers vars;
      input EquationPointers eqns;
      input Partition.Kind kind = NBPartition.Kind.ODE;
      output Matrix adj;
    protected
      Integer index, size = EquationPointers.size(eqns);
      array<ComponentRef> equation_names;
      array<UnorderedSet<ComponentRef>> occurrences;
      array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      array<UnorderedMap<ComponentRef, Solvability>> solvabilities;
      array<UnorderedSet<ComponentRef>> repetitions;
      UnorderedSet<ComponentRef> occ_set, rep_set;
      UnorderedMap<ComponentRef, Dependency> dep_map;
      UnorderedMap<ComponentRef, Solvability> sol_map;
      Mapping mapping;
    algorithm
      // only create matrix if there are any variables or equations
      if ExpandableArray.getNumberOfElements(vars.varArr) > 0 or ExpandableArray.getNumberOfElements(eqns.eqArr) > 0 then
        // create empty arrays for the structures
        equation_names  := arrayCreate(size, ComponentRef.EMPTY());
        occurrences      := arrayCreate(size, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
        dependencies    := arrayCreate(size, UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual));
        solvabilities   := arrayCreate(size, UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual));
        repetitions     := arrayCreate(size, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
        // loop over each equation and create the corresponding maps and sets
        for eqn_ptr in EquationPointers.toList(eqns) loop
          index   := UnorderedMap.getSafe(Equation.getEqnName(eqn_ptr), eqns.map, sourceInfo());
          dep_map := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
          sol_map := UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual);
          rep_set := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
          occ_set := collectDependenciesEquation(Pointer.access(eqn_ptr), kind, vars.map, dep_map, sol_map, rep_set);
          addInitialStartOccurrences(occ_set, dep_map, sol_map, rep_set, kind);
          equation_names[index] := Equation.getEqnName(eqn_ptr);
          occurrences[index]     := occ_set;
          dependencies[index]   := dep_map;
          solvabilities[index]  := sol_map;
          repetitions[index]    := rep_set;
        end for;
        // create the index mapping and the matrix
        mapping := Mapping.create(eqns, vars);
        adj := FULL(equation_names, occurrences, dependencies, solvabilities, repetitions, mapping);
      else
        adj := EMPTY(MatrixStrictness.FULL);
      end if;
      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(StringUtil.headline_1("Creating Adjacency Matrices") + "\n");
        print(EquationPointers.toString(eqns) + "\n");
        print(VariablePointers.toString(vars) + "\n");
        print(toString(adj, "Full") + "\n");
        print(solvabilityString(adj, "Full") + "\n");
        print(dependencyString(adj, "Full") + "\n");
      end if;
    end createFull;

    function replaceDependencies
      "replaces the dependencies on the keys of replacements by dependencies on their values"
      input output Matrix full;
      input UnorderedMap<ComponentRef, ComponentRef> replacements;
    protected
      UnorderedMap<ComponentRef, Dependency> deps;
      ComponentRef cref;
      Dependency dep;
    algorithm
      () := match full
        case FULL() algorithm
          for i in 1:arrayLength(full.dependencies) loop
            deps := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
            for tpl in UnorderedMap.toList(full.dependencies[i]) loop
              (cref, dep) := tpl;
              cref := replaceCref(cref, replacements);
              UnorderedMap.add(cref, Dependency.join(dep, UnorderedMap.get(cref, deps)), deps);
            end for;
            arrayUpdate(full.dependencies, i, deps);
            arrayUpdate(full.occurrences, i, UnorderedSet.fromList(list(replaceCref(c, replacements)
              for c in UnorderedSet.toList(full.occurrences[i])), ComponentRef.hash, ComponentRef.isEqual));
            arrayUpdate(full.repetitions, i, UnorderedSet.fromList(list(replaceCref(c, replacements)
              for c in UnorderedSet.toList(full.repetitions[i])), ComponentRef.hash, ComponentRef.isEqual));
          end for;
        then ();
        else ();
      end match;
    end replaceDependencies;

    function replaceCref
      input output ComponentRef cref;
      input UnorderedMap<ComponentRef, ComponentRef> replacements;
    algorithm
      cref := match UnorderedMap.get(cref, replacements)
        local
          ComponentRef r;
        case SOME(r) then r;
        else match UnorderedMap.get(ComponentRef.stripSubscriptsAll(cref), replacements)
          case SOME(r) then ComponentRef.copySubscripts(cref, r);
          else cref;
        end match;
      end match;
    end replaceCref;

    function subFull
      "creates the full matrix of a subset of equations and variables from an
      existing one, sharing its per-equation maps. eqn_indices are the indices
      of eqns in full, in the order of eqns."
      input Matrix full;
      input list<Integer> eqn_indices;
      input EquationPointers eqns;
      input VariablePointers vars;
      output Matrix sub;
    protected
      Integer size = listLength(eqn_indices), j = 1;
      array<ComponentRef> equation_names;
      array<UnorderedSet<ComponentRef>> occurrences, repetitions;
      array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      array<UnorderedMap<ComponentRef, Solvability>> solvabilities;
    algorithm
      sub := match full
        case FULL() guard(size > 0) algorithm
          equation_names  := arrayCreate(size, ComponentRef.EMPTY());
          occurrences     := arrayCreate(size, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
          dependencies    := arrayCreate(size, UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual));
          solvabilities   := arrayCreate(size, UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual));
          repetitions     := arrayCreate(size, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
          for i in eqn_indices loop
            equation_names[j] := full.equation_names[i];
            occurrences[j]    := full.occurrences[i];
            dependencies[j]   := full.dependencies[i];
            solvabilities[j]  := full.solvabilities[i];
            repetitions[j]    := full.repetitions[i];
            j := j + 1;
          end for;
        then FULL(equation_names, occurrences, dependencies, solvabilities, repetitions, Mapping.create(eqns, vars));
        else EMPTY(MatrixStrictness.FULL);
      end match;
    end subFull;

    function fullToFinal
      input Matrix full;
      input UnorderedMap<ComponentRef, Integer> vars_map;
      input UnorderedMap<ComponentRef, Integer> eqns_map;
      input EquationPointers eqns;
      input MatrixStrictness st;
      input Iterator iter = Iterator.EMPTY() "optional iterator the whole system might be surrounded by";
      output Matrix adj = upgrade(EMPTY(MatrixStrictness.FULL), full, vars_map, eqns_map, eqns, st, iter);
    end fullToFinal;

    function sparsityFilterSet
      input ComponentRef cref;
      input UnorderedSet<ComponentRef> set;
      output Boolean b = UnorderedSet.contains(cref, set) or
                         UnorderedSet.contains(ComponentRef.stripSubscriptsAll(cref), set);
    end sparsityFilterSet;

    function sparsityExpandSlice
      "a slice (e.g. i[1:2]) whose elements are seeds depends on each of the elements"
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
      output list<ComponentRef> crefs;
    protected
      Type ty;
    algorithm
      crefs := {cref};
      if not (UnorderedMap.contains(cref, diff_map) or UnorderedMap.contains(ComponentRef.stripSubscriptsAll(cref), diff_map)) then
        ty := ComponentRef.getSubscriptedType(cref);
        if Type.isArray(ty) and Type.hasKnownSize(ty) and Type.sizeOf(ty) <= Flags.getConfigInt(Flags.MAX_ARRAY_EXPANSION) then
          crefs := list(c for c guard(UnorderedMap.contains(c, diff_map)) in ComponentRef.scalarizeAll(cref, false));
          if listEmpty(crefs) then
            crefs := {cref};
          end if;
        end if;
      end if;
    end sparsityExpandSlice;

    function sparsityAddSeedDeps
      "adds the seeds of the resolved dependencies to the dependencies of a row"
      input list<LocalDep> local_deps;
      input UnorderedSet<ComponentRef> own_iters;
      input UnorderedMap<ComponentRef, list<ComponentRef>> seed_elements;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedMap<ComponentRef, Dependency> dep_map;
      input UnorderedSet<ComponentRef> rep_set;
    protected
      list<ComponentRef> inner_deps;
      Dependency dep;
      Boolean repeated;
      Option<ComponentRef> oseed_cref;
      ComponentRef seed_cref;
    algorithm
      for tpl in local_deps loop
        (inner_deps, dep, repeated) := tpl;
        inner_deps := List.flatten(list(sparsityExpandForeignIterators(c, own_iters, seed_elements) for c in inner_deps));
        for dep_cref in List.flatten(list(sparsityExpandSlice(c, diff_map) for c in inner_deps)) loop
          if sparsityFilterSet(dep_cref, seed_set) then
            // Try subscripted key first (NLS with per-element scalar seeds), then
            // base key with subscript copy (ODE/DAE with full-array base seeds).
            // Not found in either: not one of this Jacobian's own unknowns, so its
            // partial derivative here is zero -- skip instead of erroring.
            oseed_cref := match UnorderedMap.get(dep_cref, diff_map)
              case SOME(seed_cref) then SOME(seed_cref);
              else match UnorderedMap.get(ComponentRef.stripSubscriptsAll(dep_cref), diff_map)
                // Strip subscripts from the base seed before copying so that
                // origin subscripts (iterator or literal) merge onto an empty
                // template rather than clashing with existing literal subscripts.
                case SOME(seed_cref) then SOME(ComponentRef.copySubscripts(dep_cref, ComponentRef.stripSubscriptsAll(seed_cref)));
                else NONE();
              end match;
            end match;
            if isSome(oseed_cref) then
              seed_cref := Util.getOption(oseed_cref);
              UnorderedMap.add(seed_cref, dep, dep_map);
              if repeated then
                UnorderedSet.add(seed_cref, rep_set);
              end if;
            end if;
          end if;
        end for;
      end for;
    end sparsityAddSeedDeps;

    function sparsityAddTemplates
      "adds the template of a solved cref, the conditional dependencies with their restricted
      iterators. Returns all dependencies."
      input ComponentRef key;
      input list<ComponentRef> deps "unconditional seeds";
      input Iterator iter;
      input list<ConditionGroup> groups;
      input Templates template_map;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
      input UnorderedSet<ComponentRef> seed_set;
      output list<ComponentRef> all_deps = deps;
    protected
      list<ComponentRef> uncond = deps, cdeps;
      Boolean non_empty, restricted;
      Iterator cond_iter;
    algorithm
      for group in groups loop
        (non_empty, restricted, cond_iter) := sparsityRestrictIterator(iter, Util.tuple21(group));
        if non_empty then
          cdeps := List.flatten(list(Util.tuple31(t) for t in Util.tuple22(group)));
          cdeps := List.filterOnTrue(List.flatten(list(sparsityExpandSlice(c, diff_map) for c in cdeps)), function sparsityFilterSet(set = seed_set));
          all_deps := listAppend(cdeps, all_deps);
          if restricted then
            sparsityAddTemplate(key, cdeps, template_map, cond_iter);
          else
            uncond := listAppend(cdeps, uncond);
          end if;
        end if;
      end for;
      sparsityAddTemplate(key, UnorderedSet.unique_list(uncond, ComponentRef.hash, ComponentRef.isEqual), template_map, iter);
      all_deps := UnorderedSet.unique_list(all_deps, ComponentRef.hash, ComponentRef.isEqual);
    end sparsityAddTemplates;

    function sparsityIsVirtual
      input ComponentRef cref;
      output Boolean b = ComponentRef.firstName(ComponentRef.last(cref)) == VIRTUAL_STR;
    end sparsityIsVirtual;

    function sparsityVirtualCref
      "The virtual variable of a variable of an algebraic loop, $VIRT.x for x. The sparsity
      pattern resolves its dependencies at runtime with the blocks of the loop."
      input ComponentRef cref;
      output ComponentRef virtual;
    protected
      InstNode qual;
    algorithm
      qual := ComponentRef.node(ComponentRef.last(cref));
      qual := InstNode.rename(VIRTUAL_STR, qual);
      virtual := ComponentRef.append(cref, ComponentRef.fromNode(qual, Type.INTEGER()));
    end sparsityVirtualCref;

    function fullToSparsity
      input Matrix full;
      input list<StrongComponent> comps;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedSet<ComponentRef> pder_set;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
      input Boolean isAdjoint = false;
      input Option<VariablePointers> vars = NONE() "the variables of full, to collect the dependencies of equations whose name is not unique";
      output Matrix sparsity;

      type Dependencies = list<ComponentRef>;
      type Indices = list<Integer>;
      type CrefSet = UnorderedSet<ComponentRef>;
    algorithm
      sparsity := match full
        local
          UnorderedMap<ComponentRef, Integer> index_map = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
          UnorderedMap<ComponentRef, Dependencies> inner_map = UnorderedMap.new<Dependencies>(ComponentRef.hash, ComponentRef.isEqual);
          UnorderedMap<ComponentRef, Dependencies> inner_keys = UnorderedMap.new<Dependencies>(ComponentRef.hash, ComponentRef.isEqual);
          UnorderedMap<ComponentRef, CrefSet> inner_sets = UnorderedMap.new<CrefSet>(ComponentRef.hash, ComponentRef.isEqual);
          list<Pointer<Equation>> eqns;
          list<ComponentRef> var_crefs, pder_crefs, tmp_crefs, comp_pder_crefs, comp_tmp_crefs;
          UnorderedSet<ComponentRef> own_vars "the variables a single equation solves";
          UnorderedSet<ComponentRef> inner_set;
          ComponentRef eqn_name, dep_cref, pder_cref;
          Integer eqn_index;
          Iterator iter;
          Dependency dep;
          list<tuple<list<ComponentRef>, Dependency, Boolean>> local_deps;
          Boolean repeated;
          list<ComponentRef> inner_deps;
          Boolean changed;
          Option<list<ComponentRef>> inner_opt;
          UnorderedMap<ComponentRef, Dependency> dep_map;
          UnorderedSet<ComponentRef> rep_set;

          list<ComponentRef> eqn_names = {};
          list<Iterator> eqn_iters = {};
          list<UnorderedMap<ComponentRef, Dependency>> deps = {};
          list<UnorderedSet<ComponentRef>> reps = {};
          list<list<ComponentRef>> solved_crefs = {};
          list<ComponentRef> iter_names;
          list<ComponentRef> rec_iters;
          UnorderedSet<ComponentRef> own_iters;
          UnorderedMap<ComponentRef, Dependencies> seed_elements = UnorderedMap.new<Dependencies>(ComponentRef.hash, ComponentRef.isEqual);
          UnorderedSet<ComponentRef> no_iters = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
          UnorderedMap<ComponentRef, SliceAliases> slice_map = UnorderedMap.new<SliceAliases>(ComponentRef.hash, ComponentRef.isEqual);
          Templates template_map = sparsityTemplatesNew();
          Boolean handled, tpl_handled, loop_union, single, is_virtual;
          Option<LoopMembers> virtual_members;
          LoopMembers members;
          UnorderedSet<ComponentRef> virtual_vars = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual) "loop variables solved by their loops only";
          UnorderedMap<ComponentRef, Positions> partial_vars = UnorderedMap.new<Positions>(ComponentRef.hash, ComponentRef.isEqual) "loop variables with other elements solved elsewhere, the positions of the loop elements";
          PositionCache position_cache = UnorderedMap.new<CachedPositions>(ComponentRef.hash, ComponentRef.isEqual);
          Positions positions;
          UnorderedSet<ComponentRef> loop_vvars;
          list<LoopMembers> loops = {};
          ComponentRef v_base;
          VirtualDep vdep;
          list<Iterator> row_iters;
          InnerTemplates own_templates;
          Templates own_map;
          StrongComponent comp;
          UnorderedSet<ComponentRef> loop_deps;
          list<ComponentRef> alias_deps, template_deps;
          UnorderedMap<ComponentRef, Dependency> eqn_deps;
          Iterator eqn_iter;
          UnorderedMap<ComponentRef, ComponentRef> origins;
          list<ComponentRef> template_crefs;
          list<ComponentRef> solved_keys;
          UnorderedSet<ComponentRef> eqn_reps;
          VariablePointers full_vars;
          UnorderedMap<ComponentRef, EquationPointer> first_eqns = UnorderedMap.new<EquationPointer>(ComponentRef.hash, ComponentRef.isEqual);
          UnorderedSet<ComponentRef> shared_names = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
          list<ConditionalDeps> conditionals;
          list<tuple<list<Condition>, LocalDep>> cond_deps;
          list<ConditionGroup> cond_groups;
          list<tuple<Iterator, UnorderedMap<ComponentRef, Dependency>, UnorderedSet<ComponentRef>>> extra_rows;
          list<tuple<Iterator, list<LocalDep>>> cond_rows "dependencies of virtual loop rows that hold for some iterations only";
          list<LocalDep> row_local;
          list<ComponentRef> row_crefs, uncovered;
          Boolean ok;
          Boolean non_empty, restricted;
          Iterator cond_iter, tpl_iter;
          list<Iterator> tpl_iters "the boxes of the iterations the component solves";
          UnorderedMap<ComponentRef, Dependency> c_map;
          UnorderedSet<ComponentRef> c_rep;
          UnorderedMap<ComponentRef, Indices> loop_slices;
          Iterator block_iter;
          list<ComponentRef> block_keys;
          UnorderedMap<ComponentRef, Dependency> block_seeds;

        case FULL() algorithm
          // create the equation name -> index map
          for i in 1:arrayLength(full.equation_names) loop
            UnorderedMap.add(full.equation_names[i], i, index_map);
          end for;

          // element seeds by variable name, for dependencies with iterators that can not be resolved
          for key in UnorderedMap.keyList(diff_map) loop
            if ComponentRef.hasSubscripts(key) and List.all(ComponentRef.subscriptsAllFlat(key), Subscript.isLiteral)
               and not UnorderedMap.contains(ComponentRef.stripSubscriptsAll(key), diff_map) then
              UnorderedMap.add(ComponentRef.stripSubscriptsAll(key), key :: UnorderedMap.getOrDefault(ComponentRef.stripSubscriptsAll(key), seed_elements, {}), seed_elements);
            end if;
          end for;

          // slices of a for-equation solved as scalar equations share its name, full only has
          // the dependencies of one of them
          for c in comps loop
            for eqn in StrongComponent.getEquations(c) loop
              eqn_name := Equation.getEqnName(eqn);
              () := match UnorderedMap.get(eqn_name, first_eqns)
                local
                  EquationPointer oeqn;
                case SOME(oeqn) guard(not referenceEq(oeqn, eqn)) algorithm
                  UnorderedSet.add(eqn_name, shared_names);
                then ();
                case SOME(_) then ();
                else algorithm
                  UnorderedMap.add(eqn_name, eqn, first_eqns);
                then ();
              end match;
            end for;
          end for;

          // get only relevant equations
          // check equation name. (STRONG COMPONENTS, NO NEED FOR EQUATIONS?)
          //    if it is EITHER inner or result, map all deps with tmp
          //    if it is an inner equation save the mapping to tmp name -> deps
          //    if it is a result equation save the mapping to final name -> deps
          for tpl in sparsityLoopComps(comps, seed_set, pder_set, isAdjoint, vars) loop
            (comp, virtual_members) := tpl;
            is_virtual := isSome(virtual_members);
            eqns      := StrongComponent.getEquations(comp);
            var_crefs := sparsityForElements(comp, StrongComponent.getVariableCrefs(comp));

            // the variables of the loop are virtual columns, its equations virtual rows
            loop_vvars := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
            if is_virtual then
              SOME(members) := virtual_members;
              eqns := sparsityLoopEquations(comp);
              for m in members loop
                (iter, dep_cref) := m;
                pder_cref := ComponentRef.stripSubscriptsAll(dep_cref);
                if ComponentRef.isEqual(pder_cref, dep_cref) then
                  UnorderedSet.add(pder_cref, virtual_vars);
                else
                  if not UnorderedMap.contains(pder_cref, partial_vars) then
                    UnorderedMap.add(pder_cref, UnorderedSet.new(Util.id, intEq), partial_vars);
                  end if;
                  positions := UnorderedMap.getSafe(pder_cref, partial_vars, sourceInfo());
                  for p in sparsityPositions(iter, dep_cref, position_cache) loop
                    UnorderedSet.add(p, positions);
                  end for;
                end if;
                v_base := sparsityVirtualCref(pder_cref);
                UnorderedSet.add(v_base, loop_vvars);
                UnorderedSet.add(v_base, seed_set);
                UnorderedMap.add(v_base, v_base, diff_map);
              end for;
              loops := list((Util.tuple21(m), sparsityVirtualCref(Util.tuple22(m))) for m in members) :: loops;
            end if;

            // an algebraic loop of independent blocks gets elementwise dependencies
            (comp_pder_crefs, comp_tmp_crefs) := List.splitOnTrue(var_crefs, function sparsityFilterSet(set = pder_set));
            handled := false;
            if StrongComponent.isAlgebraicLoop(comp) and not is_virtual then
              (handled, block_iter, block_keys, block_seeds) := sparsityLoopBlocks(comp, var_crefs, full.dependencies, index_map, seed_set, inner_map, inner_keys, inner_sets, template_map, slice_map, seed_elements);
            end if;
            // the result variables of independent blocks are rows of the block frame
            if handled and not listEmpty(comp_pder_crefs) then
              (iter_names, _, _) := Iterator.getFrames(block_iter);
              for key in list(k for k guard sparsityFilterSet(k, pder_set) in block_keys) loop
                dep_map := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
                rep_set := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
                sparsityAddSeedDeps(list(({Util.tuple21(t)}, Util.tuple22(t), false) for t in UnorderedMap.toList(block_seeds)),
                  UnorderedSet.fromList(iter_names, ComponentRef.hash, ComponentRef.isEqual), seed_elements, diff_map, seed_set, dep_map, rep_set);
                sparsityRemoveCovered(dep_map, rep_set);
                eqn_names     := Equation.getEqnName(listHead(eqns)) :: eqn_names;
                eqn_iters     := block_iter :: eqn_iters;
                deps          := dep_map :: deps;
                reps          := rep_set :: reps;
                solved_crefs  := {if isAdjoint then ComponentRef.copySubscripts(key, ComponentRef.stripSubscriptsAll(UnorderedMap.getSafe(ComponentRef.stripSubscriptsAll(key), diff_map, sourceInfo())))
                  else BVariable.getPartnerCref(key, function BVariable.getVarPDer(isTmp = false))} :: solved_crefs;
              end for;
            end if;
            // all inner variables of a loop depend on the union of its equations, add it once
            single := List.hasOneElement(eqns) and not StrongComponent.isAlgebraicLoop(comp);
            loop_union := not handled and not is_virtual and List.hasSeveralElements(eqns) and listEmpty(comp_pder_crefs);
            loop_deps := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
            loop_slices := UnorderedMap.new<Indices>(ComponentRef.hash, ComponentRef.isEqual);
            for slice in listAppend(StrongComponent.getResidualSlices(comp), sparsityInnerSlices(comp)) loop
              UnorderedMap.add(Equation.getEqnName(Slice.getT(slice)), listAppend(slice.indices,
                UnorderedMap.getOrDefault(Equation.getEqnName(Slice.getT(slice)), loop_slices, {})), loop_slices);
            end for;
            for eqn in (if handled then {} else eqns) loop
              eqn_name    := Equation.getEqnName(eqn);
              eqn_index   := UnorderedMap.getSafe(eqn_name, index_map, sourceInfo());
              eqn_iter    := Equation.getForIterator(Pointer.access(eqn));
              tpl_iters   := sparsityTemplateIterators(comp, eqn_iter);
              eqn_deps    := full.dependencies[eqn_index];
              eqn_reps    := full.repetitions[eqn_index];
              if isSome(vars) and UnorderedSet.contains(eqn_name, shared_names) then
                SOME(full_vars) := vars;
                eqn_deps := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
                eqn_reps := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
                collectDependenciesEquation(Pointer.access(eqn), NBPartition.Kind.ODE, full_vars.map, eqn_deps,
                  UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual), eqn_reps);
              end if;
              // the iterations of a loop are given by its slices
              row_iters := {};
              if is_virtual and UnorderedMap.contains(eqn_name, loop_slices) and List.hasSeveralElements(UnorderedSet.unique_list(UnorderedMap.getSafe(eqn_name, loop_slices, sourceInfo()), Util.id, intEq)) then
                // the rows of a virtual loop are its iterations, as boxes
                row_iters := sparsityBoxIterators(eqn_iter, UnorderedMap.getSafe(eqn_name, loop_slices, sourceInfo()));
              elseif UnorderedMap.contains(eqn_name, loop_slices) then
                (eqn_deps, eqn_reps, ok) := sparsityBindIterations(eqn, UnorderedMap.getSafe(eqn_name, loop_slices, sourceInfo()), eqn_deps, eqn_reps);
                if ok then
                  eqn_iter := Iterator.EMPTY();
                end if;
              end if;
              if listEmpty(row_iters) then
                row_iters := {eqn_iter};
              end if;
              origins     := UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
              template_crefs := {};
              if single then
                (eqn_iter, eqn_deps, origins, template_crefs) := sparsityElementwise(Pointer.access(eqn), eqn_iter, eqn_deps, var_crefs);
              end if;

              // map the dependencies with the inner maps
              local_deps  := {};
              cond_deps   := {};
              changed     := false;
              // the variable a single equation solves is no input of it (the residual of a loop
              // uses the loop variables, they are resolved through the inner equations)
              own_vars := UnorderedSet.fromList(if single then var_crefs else {}, ComponentRef.hash, ComponentRef.isEqual);
              for tpl in list(t for t guard(not UnorderedSet.contains(UnorderedMap.getOrDefault(Util.tuple21(t), origins, Util.tuple21(t)), own_vars))
                  in UnorderedMap.toList(eqn_deps)) loop
                (dep_cref, dep) := tpl;
                repeated := UnorderedSet.contains(UnorderedMap.getOrDefault(dep_cref, origins, dep_cref), eqn_reps);
                vdep := sparsityVirtualDep(dep_cref, eqn_iter, virtual_vars, partial_vars, position_cache);
                (inner_deps, changed) := match UnorderedMap.get(dep_cref, inner_map)
                  case _ guard vdep == VirtualDep.ONLY
                    then ({sparsityVirtualCref(dep_cref)}, true);
                  // with resizable arrays other slices of the variable (e.g. solved by an algebraic
                  // loop) can have the same iterator but another range, also use their dependencies
                  // other components can solve other slices of the variable (with the same cref, but other
                  // ranges, or another cref), the stored dependencies are those of this slice only
                  case SOME(inner_deps) guard not sparsityFilterSet(dep_cref, seed_set) and ComponentRef.hasSubscripts(dep_cref) algorithm
                    solved_keys := UnorderedMap.getOrDefault(ComponentRef.stripSubscriptsAll(dep_cref), inner_keys, {});
                    inner_opt := UnorderedMap.get(ComponentRef.stripSubscriptsAll(dep_cref), inner_map);
                    if listLength(solved_keys) > 1 and isSome(inner_opt) then
                      // the templates of the slices address their elements, the iterators of whole
                      // dependencies of other slices can not be matched
                      (tpl_handled, template_deps, conditionals, uncovered) := sparsityTemplateDeps(dep_cref, template_map, eqn_iter, inner_map, inner_keys);
                      if tpl_handled then
                        template_deps := listAppend(template_deps, List.flatten(list(sparsityExpandForeignIterators(c, no_iters, seed_elements) for c in uncovered)));
                        inner_deps := if sparsityIsResizable(dep_cref) then UnorderedSet.unique_list(listAppend(inner_deps, template_deps), ComponentRef.hash, ComponentRef.isEqual) else template_deps;
                        cond_deps := listAppend(list((Util.tuple21(c), (Util.tuple22(c), dep, repeated)) for c in conditionals), cond_deps);
                      else
                        inner_set := UnorderedSet.fromList(inner_deps, ComponentRef.hash, ComponentRef.isEqual);
                        inner_deps := UnorderedSet.unique_list(listAppend(inner_deps, List.flatten(list(sparsityExpandForeignIterators(c, no_iters, seed_elements)
                          for c guard not UnorderedSet.contains(c, inner_set) in Util.getOption(inner_opt)))), ComponentRef.hash, ComponentRef.isEqual);
                      end if;
                    else
                      // the restricted templates of the same cref give the dependencies of some iterations only
                      own_templates := list(t for t guard(ComponentRef.isEqual(Util.tuple31(t), dep_cref))
                        in sparsityTemplateCandidates(dep_cref, ComponentRef.stripSubscriptsAll(dep_cref), template_map));
                      if List.hasSeveralElements(own_templates) then
                        own_map := sparsityTemplatesNew();
                        sparsityTemplatesSet(ComponentRef.stripSubscriptsAll(dep_cref), own_templates, own_map);
                        (tpl_handled, template_deps, conditionals, uncovered) := sparsityTemplateDeps(dep_cref, own_map, eqn_iter, inner_map, inner_keys);
                        if tpl_handled then
                          inner_deps := listAppend(template_deps, List.flatten(list(sparsityExpandForeignIterators(c, no_iters, seed_elements) for c in uncovered)));
                          cond_deps := listAppend(list((Util.tuple21(c), (Util.tuple22(c), dep, repeated)) for c in conditionals), cond_deps);
                        end if;
                      end if;
                    end if;
                  then (inner_deps, true);
                  case SOME(inner_deps) then (inner_deps, true);
                  else algorithm
                    // Base-key fallback for subscripted inner LS vars (partial-slice NLS).
                    // Guard prevents outer seed elements (which strip to the same base key
                    // that may be in inner_map) from being misclassified as inner deps.
                    inner_deps := {dep_cref};
                    alias_deps := if sparsityFilterSet(dep_cref, seed_set) then {} else sparsitySliceAliasDeps(dep_cref, slice_map);
                    handled := false;
                    template_deps := {};
                    conditionals := {};
                    if not sparsityFilterSet(dep_cref, seed_set) then
                      (handled, template_deps, conditionals, uncovered) := sparsityTemplateDeps(dep_cref, template_map, eqn_iter, inner_map, inner_keys);
                      template_deps := listAppend(template_deps, List.flatten(list(sparsityExpandForeignIterators(c, no_iters, seed_elements) for c in uncovered)));
                    end if;
                    if not listEmpty(alias_deps) then
                      inner_deps := dep_cref :: alias_deps;
                      changed := true;
                    elseif handled then
                      inner_deps := dep_cref :: template_deps;
                      cond_deps := listAppend(list((Util.tuple21(c), (Util.tuple22(c), dep, repeated)) for c in conditionals), cond_deps);
                      changed := true;
                    elseif not sparsityFilterSet(dep_cref, seed_set) then
                      inner_opt := UnorderedMap.get(ComponentRef.stripSubscriptsAll(dep_cref), inner_map);
                      if isSome(inner_opt) then
                        // keep the cref itself, other elements of the same array might be seeds.
                        // iterators of the found dependencies belong to another equation and can not be
                        // matched with the ones of this equation (e.g. x[i+1] = y[i]), use all elements
                        inner_deps := dep_cref :: List.flatten(list(sparsityExpandForeignIterators(c, no_iters, seed_elements) for c in Util.getOption(inner_opt)));
                        changed := true;
                      end if;
                    end if;
                  then (inner_deps, changed);
                end match;
                // the elements solved elsewhere are found as usual
                if vdep == VirtualDep.BOTH then
                  inner_deps := sparsityVirtualCref(dep_cref) :: inner_deps;
                  changed := true;
                end if;
                local_deps := (inner_deps, dep, repeated) :: local_deps;
              end for;

              // a recurrence x[i] = f(x[i + 1]) depends on all elements its chain reaches
              if not Iterator.isEmpty(eqn_iter) and not StrongComponent.isAlgebraicLoop(comp)
                 and sparsityIsRecurrence(var_crefs, UnorderedMap.keyList(eqn_deps), origins) then
                (iter_names, _, _) := Iterator.getFrames(eqn_iter);
                rec_iters := sparsityRecurrenceIterators(var_crefs, UnorderedMap.keyList(eqn_deps), origins, iter_names);
                iter_names := list(c for c guard not List.contains(rec_iters, c, ComponentRef.isEqual) in iter_names);
                local_deps := list(sparsityRecurrenceDep(d, iter_names) for d in local_deps);
                cond_deps := list((list(c for c guard List.contains(iter_names, Util.tuple21(c), ComponentRef.isEqual) in Util.tuple21(cd)),
                  sparsityRecurrenceDep(Util.tuple22(cd), iter_names)) for cd in cond_deps);
                local_deps := listAppend(list(Util.tuple22(cd) for cd guard listEmpty(Util.tuple21(cd)) in cond_deps), local_deps);
                cond_deps := list(cd for cd guard not listEmpty(Util.tuple21(cd)) in cond_deps);
                changed := true;
              end if;

              // dependencies of some iterations only, the iterations of a loop are not its rows
              cond_deps := list(c for c guard Util.tuple31(sparsityRestrictIterator(eqn_iter, Util.tuple21(c))) in cond_deps);
              if is_virtual then
                cond_groups := sparsityGroupConditions(cond_deps);
                tpl_iter := Iterator.EMPTY();
              elseif StrongComponent.isAlgebraicLoop(comp) then
                local_deps := listAppend(list(Util.tuple22(c) for c in cond_deps), local_deps);
                cond_groups := {};
                tpl_iter := Iterator.EMPTY();
              else
                cond_groups := sparsityGroupConditions(cond_deps);
                tpl_iter := eqn_iter;
              end if;
              // the slices are iterations of the iterator of the equation
              if not Iterator.isEqual(tpl_iter, Equation.getForIterator(Pointer.access(eqn))) then
                tpl_iters := {tpl_iter};
              end if;

              pder_crefs := comp_pder_crefs;
              tmp_crefs := comp_tmp_crefs;

              // a row of the loop, see resolveLoopPairs
              if is_virtual then
                (iter_names, _, _) := Iterator.getFrames(eqn_iter);
                own_iters := UnorderedSet.fromList(iter_names, ComponentRef.hash, ComponentRef.isEqual);
                for r_iter in row_iters loop
                  // dependencies of some iterations only are extra rows of these iterations
                  row_local := local_deps;
                  cond_rows := {};
                  for group in cond_groups loop
                    (non_empty, restricted, cond_iter) := sparsityRestrictIterator(r_iter, Util.tuple21(group));
                    if non_empty and restricted then
                      cond_rows := (cond_iter, Util.tuple22(group)) :: cond_rows;
                    elseif non_empty then
                      row_local := listAppend(Util.tuple22(group), row_local);
                    end if;
                  end for;
                  (dep_map, rep_set) := sparsityLoopRowDeps(row_local, own_iters, seed_elements, diff_map, seed_set);
                  // the loop variables of the row can also be in dependencies of some iterations only
                  row_crefs := sparsityLoopRow(if listEmpty(cond_rows) then dep_map else Util.tuple21(sparsityLoopRowDeps(
                    listAppend(row_local, List.flatten(list(Util.tuple22(c) for c in cond_rows))), own_iters, seed_elements, diff_map, seed_set)),
                    loop_vvars, iter_names, r_iter, virtual_vars, partial_vars, position_cache);
                  if not listEmpty(row_crefs) then
                    eqn_names     := eqn_name :: eqn_names;
                    eqn_iters     := r_iter :: eqn_iters;
                    deps          := dep_map :: deps;
                    reps          := rep_set :: reps;
                    solved_crefs  := row_crefs :: solved_crefs;
                    for cond_row in cond_rows loop
                      (dep_map, rep_set) := sparsityLoopRowDeps(Util.tuple22(cond_row), own_iters, seed_elements, diff_map, seed_set);
                      eqn_names     := eqn_name :: eqn_names;
                      eqn_iters     := Util.tuple21(cond_row) :: eqn_iters;
                      deps          := dep_map :: deps;
                      reps          := rep_set :: reps;
                      solved_crefs  := row_crefs :: solved_crefs;
                    end for;
                  end if;
                end for;
                pder_crefs := {};
                tmp_crefs := {};
              end if;

              // handle result rows
              if not listEmpty(pder_crefs) then
               // create a new dependency map for this row and get all relevant seeds
                dep_map := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
                rep_set := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
                (iter_names, _, _) := Iterator.getFrames(eqn_iter);
                // the rows of an algebraic loop are its variables, not the iterations of this equation
                own_iters := if StrongComponent.isAlgebraicLoop(comp) then no_iters
                  else UnorderedSet.fromList(iter_names, ComponentRef.hash, ComponentRef.isEqual);
                sparsityAddSeedDeps(local_deps, own_iters, seed_elements, diff_map, seed_set, dep_map, rep_set);
                extra_rows := {};
                for group in cond_groups loop
                  (non_empty, restricted, cond_iter) := sparsityRestrictIterator(eqn_iter, Util.tuple21(group));
                  if non_empty and restricted then
                    c_map := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
                    c_rep := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
                    sparsityAddSeedDeps(Util.tuple22(group), own_iters, seed_elements, diff_map, seed_set, c_map, c_rep);
                    sparsityRemoveCovered(c_map, c_rep);
                    extra_rows := (cond_iter, c_map, c_rep) :: extra_rows;
                  elseif non_empty then
                    sparsityAddSeedDeps(Util.tuple22(group), own_iters, seed_elements, diff_map, seed_set, dep_map, rep_set);
                  end if;
                end for;

                sparsityRemoveCovered(dep_map, rep_set);

                // Store result variables (state derivatives) in inner_map so later
                // result equations can trace transitive dependencies through them.
                // e.g. der(x_i) = f(der(x_j), x_k) with der(x_j) = g(x_s) -> x_s dep.
                if changed then
                  inner_deps := List.flatten(list(Util.tuple31(tpl) for tpl in local_deps));
                  inner_deps := UnorderedSet.unique_list(inner_deps, ComponentRef.hash, ComponentRef.isEqual);
                else
                  inner_deps := UnorderedMap.keyList(eqn_deps);
                end if;
                inner_deps := List.filterOnTrue(List.flatten(list(sparsityExpandSlice(c, diff_map) for c in inner_deps)), function sparsityFilterSet(set = seed_set));
                for cref in sparsityLoopSolved(comp, pder_crefs) loop
                  sparsityAddInner(cref, UnorderedSet.unique_list(List.flatten(list(sparsityAddTemplates(sparsityTemplateKey(cref, template_crefs), inner_deps, i, cond_groups, template_map, diff_map, seed_set) for i in tpl_iters)), ComponentRef.hash, ComponentRef.isEqual), inner_map, inner_keys, inner_sets);
                end for;
                // the rows of an elementwise equation are its elements
                pder_crefs := list(sparsityTemplateKey(cref, template_crefs) for cref in pder_crefs);

                if StrongComponent.isAlgebraicLoop(comp) then
                  pder_crefs := sparsityLoopRows(comp, pder_crefs);
                  eqn_iter := Iterator.EMPTY();
                end if;

                if isAdjoint then
                  // The adjoint evaluates rows of the primal Jacobian. Map each
                  // primal result row to its adjoint seed variable. The runtime
                  // later transposes the generated primal CSC pattern to CSR.
                  pder_crefs := list(
                    match UnorderedMap.get(ComponentRef.stripSubscriptsAll(cref), diff_map)
                      case SOME(pder_cref) then ComponentRef.copySubscripts(cref, pder_cref);
                      else algorithm
                        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed because no adjoint seed was found for "
                          + ComponentRef.toString(cref) + " in diff_map."});
                      then fail();
                    end match
                  for cref in pder_crefs);
                else
                  try
                    pder_crefs := list(BVariable.getPartnerCref(cref, function BVariable.getVarPDer(isTmp = false)) for cref in pder_crefs);
                  else
                    Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + List.toString(pder_crefs, ComponentRef.toString)
                      + " because they were supposed to be a row vars but at least one does not have a corresponding partial derivative."});
                    fail();
                  end try;
                end if;

                // save the row/result dependencies
                // get the iterators (potentially need local iterators?)
                eqn_names     := eqn_name :: eqn_names;
                eqn_iters     := eqn_iter :: eqn_iters;
                deps          := dep_map :: deps;
                reps          := rep_set :: reps;
                solved_crefs  := pder_crefs :: solved_crefs;
                for row in extra_rows loop
                  (cond_iter, c_map, c_rep) := row;
                  // the rows of a restricted iterator have to be given by the positions in the full one
                  (ok, row_crefs) := sparsityRowPositions(pder_crefs, eqn_iter);
                  eqn_names     := eqn_name :: eqn_names;
                  eqn_iters     := (if ok then cond_iter else eqn_iter) :: eqn_iters;
                  deps          := c_map :: deps;
                  reps          := c_rep :: reps;
                  solved_crefs  := (if ok then row_crefs else pder_crefs) :: solved_crefs;
                end for;
              end if;

              // handle inner temporary dependencies
              if not listEmpty(tmp_crefs) then
               if changed then
                  // some dependencies were mapped. additional dependency information is irrelevant
                  inner_deps := List.flatten(list(Util.tuple31(tpl) for tpl in local_deps));
                  inner_deps := UnorderedSet.unique_list(inner_deps, ComponentRef.hash, ComponentRef.isEqual);
                else
                  // nothing changed, just use the original dependencies
                  inner_deps := UnorderedMap.keyList(eqn_deps);
                end if;

                // filter inner dependencies for relevant seeds and add
                inner_deps := List.filterOnTrue(List.flatten(list(sparsityExpandSlice(c, diff_map) for c in inner_deps)), function sparsityFilterSet(set = seed_set));
                // the variables of an algebraic loop depend on whole resizable arrays, the iterators
                // of its equations do not correspond to the ones of other equations
                // (dependencies without iterators, e.g. x[2, N], stay exact)
                if Flags.getConfigBool(Flags.RESIZABLE_ARRAYS) and StrongComponent.isAlgebraicLoop(comp) then
                  inner_deps := UnorderedSet.unique_list(list(if sparsityCrefHasIterator(c) and sparsityIsResizable(c) then ComponentRef.stripSubscriptsAll(c) else c
                    for c in inner_deps), ComponentRef.hash, ComponentRef.isEqual);
                end if;
                if loop_union then
                  for c in inner_deps loop
                    UnorderedSet.add(c, loop_deps);
                  end for;
                else
                  for cref in sparsityLoopSolved(comp, tmp_crefs) loop
                    sparsityAddInner(cref, UnorderedSet.unique_list(List.flatten(list(sparsityAddTemplates(sparsityTemplateKey(cref, template_crefs), inner_deps, i, cond_groups, template_map, diff_map, seed_set) for i in tpl_iters)), ComponentRef.hash, ComponentRef.isEqual), inner_map, inner_keys, inner_sets);
                  end for;
                end if;
                sparsityAddSliceAlias(Pointer.access(eqn), tmp_crefs, seed_set, slice_map);
              end if;
            end for;

            if loop_union then
              inner_deps := UnorderedSet.toList(loop_deps);
              for cref in sparsityLoopSolved(comp, var_crefs) loop
                sparsityAddInner(cref, inner_deps, inner_map, inner_keys, inner_sets, true);
                sparsityAddTemplate(sparsityTemplateKey(cref, {}), inner_deps, template_map);
              end for;
            end if;
          end for;
        then SPARSITY(
          equation_names      = listArray(listReverse(eqn_names)),
          equation_iterators  = listArray(listReverse(eqn_iters)),
          dependencies        = listArray(listReverse(deps)),
          repetitions         = listArray(listReverse(reps)),
          solved_crefs        = listArray(listReverse(solved_crefs)),
          loops               = listReverse(loops));

        case EMPTY() then SPARSITY(
          equation_names      = listArray({}),
          equation_iterators  = listArray({}),
          dependencies        = listArray({}),
          repetitions         = listArray({}),
          solved_crefs        = listArray({}),
          loops               = {});

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong matrix type.
            Expected: full, Got :" + strictnessString(getStrictness(full)) + "."});
        then fail();
      end match;

      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(toString(sparsity) + "\n");
      end if;
    end fullToSparsity;

    function sparsityLoopComps
      "the components with the loop members of algebraic loops whose blocks are resolved at runtime
      (see sparsityVirtualMembers), those come with their inner components instead of after them.
      The initial guesses of iteration arrays are skipped."
      input list<StrongComponent> comps;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedSet<ComponentRef> pder_set;
      input Boolean isAdjoint;
      input Option<VariablePointers> vars;
      output list<tuple<StrongComponent, Option<LoopMembers>>> result = {};
      type Comps = list<StrongComponent>;
    protected
      list<StrongComponent> inner_comps;
      Option<LoopMembers> members;
      UnorderedSet<ComponentRef> iteration_arrays = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
      UnorderedMap<ComponentRef, Comps> solvers = UnorderedMap.new<Comps>(ComponentRef.hash, ComponentRef.isEqual);
      ComponentRef name;
    algorithm
      for comp in comps loop
        for cref in StrongComponent.getVariableCrefs(comp) loop
          name := ComponentRef.stripSubscriptsAll(cref);
          UnorderedMap.add(name, comp :: UnorderedMap.getOrDefault(name, solvers, {}), solvers);
        end for;
        sparsityAddIterationArrays(comp, iteration_arrays);
      end for;

      for comp in comps loop
        // the initial guess of an iteration array (see Tearing.iterationArrays) is overwritten by its loop
        if not StrongComponent.isAlgebraicLoop(comp) and not UnorderedSet.isEmpty(iteration_arrays) and List.all(StrongComponent.getVariableCrefs(comp),
           function sparsityFilterSet(set = iteration_arrays)) then
          continue;
        end if;
        members := if isAdjoint then NONE() else sparsityVirtualMembers(comp, solvers, seed_set, pder_set, vars);
        if isSome(members) then
          inner_comps := sparsityInnerComps(comp);
          result := list(t for t guard not List.any(inner_comps, function sparsityCompRefEq(c1 = Util.tuple21(t))) in result);
          result := (comp, members) :: result;
          continue;
        end if;
        result := (comp, NONE()) :: result;
      end for;
      result := listReverse(result);
    end sparsityLoopComps;

    function sparsityVirtualMembers
      "The elements an algebraic loop solves, with the iterators of their elements, if its variables
      are virtual: no part of them is a seed or a result. Its blocks are resolved at runtime (see
      sparsityVirtualCref). Elements of the variables can be solved elsewhere."
      input StrongComponent comp;
      input UnorderedMap<ComponentRef, list<StrongComponent>> solvers;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedSet<ComponentRef> pder_set;
      input Option<VariablePointers> vars "the differentiated variables, members without derivative (e.g. discrete) are skipped";
      output Option<LoopMembers> members = NONE();
    protected
      LoopMembers result = {}, parts = {};
      ComponentRef name;
      Boolean ok;
      list<StrongComponent> inner_comps;
      UnorderedSet<ComponentRef> whole = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    algorithm
      if not StrongComponent.isAlgebraicLoop(comp) then
        return;
      end if;
      inner_comps := sparsityInnerComps(comp);
      for cref in StrongComponent.getVariableCrefs(comp) loop
        name := ComponentRef.stripSubscriptsAll(cref);
        if sparsityFilterSet(name, seed_set) or sparsityFilterSet(name, pder_set) then
          return;
        end if;
        // variables solved by the loop only are whole members
        if not UnorderedSet.contains(name, whole) and List.all(UnorderedMap.getOrDefault(name, solvers, {}),
           function sparsityIsLoopComp(loop_comp = comp, inner_comps = inner_comps)) then
          UnorderedSet.add(name, whole);
          result := (Iterator.EMPTY(), name) :: result;
        end if;
      end for;
      () := match StrongComponent.removeAlias(comp)
        local
          list<Slice<VariablePointer>> iteration_vars;
        case StrongComponent.ALGEBRAIC_LOOP(strict = NBTearing.TEARING_SET(iteration_vars = iteration_vars)) algorithm
          for slice in iteration_vars loop
            name := BVariable.getVarName(Slice.getT(slice));
            if not UnorderedSet.contains(name, whole) then
              if not listEmpty(slice.indices) then
                return;
              end if;
              result := (Iterator.EMPTY(), name) :: result;
            end if;
          end for;
        then ();
        else algorithm
          return;
        then ();
      end match;
      for c in inner_comps loop
        if not List.all(StrongComponent.getVariableCrefs(c), function sparsityFilterSet(set = whole)) then
          (parts, ok) := sparsityAddMember(c, parts);
          if not ok then
            return;
          end if;
        end if;
      end for;
      result := listAppend(listReverse(result), listReverse(parts));
      if isSome(vars) then
        result := list(m for m guard sparsityIsDifferentiated(Util.tuple22(m), Util.getOption(vars)) in result);
      end if;
      if not listEmpty(result) then
        members := SOME(result);
      end if;
    end sparsityVirtualMembers;

    function sparsityIsDifferentiated
      input ComponentRef cref;
      input VariablePointers vars;
      output Boolean b = VariablePointers.containsCref(cref, vars)
        or VariablePointers.containsCref(ComponentRef.stripSubscriptsAll(cref), vars);
    end sparsityIsDifferentiated;

    function sparsityAddMember
      "adds the elements an inner component of an algebraic loop solves, false if they can not be given"
      input StrongComponent comp;
      input output LoopMembers members;
      output Boolean ok = true;
    algorithm
      () := match comp
        case StrongComponent.SINGLE_COMPONENT() algorithm
          members := (Iterator.EMPTY(), BVariable.getVarName(comp.var)) :: members;
        then ();
        case StrongComponent.SLICED_COMPONENT() guard not sparsityCrefHasIterator(comp.var_cref) algorithm
          members := (Iterator.EMPTY(), comp.var_cref) :: members;
        then ();
        case StrongComponent.RESIZABLE_COMPONENT() algorithm
          (members, ok) := sparsityAddSliceMembers(comp.var_cref, comp.eqn, members);
        then ();
        case StrongComponent.GENERIC_COMPONENT() algorithm
          (members, ok) := sparsityAddSliceMembers(comp.var_cref, comp.eqn, members);
        then ();
        else algorithm
          ok := false;
        then ();
      end match;
    end sparsityAddMember;

    function sparsityAddSliceMembers
      "adds the elements a slice of a for-equation solves, one member per box of its iterations"
      input ComponentRef cref;
      input Slice<EquationPointer> eqn;
      input output LoopMembers members;
      output Boolean ok = true;
    protected
      Iterator iter = Equation.getForIterator(Pointer.access(Slice.getT(eqn)));
      Option<Iterator> o_iter;
    algorithm
      if Iterator.isEmpty(iter) then
        ok := not sparsityCrefHasIterator(cref);
        members := (iter, cref) :: members;
      elseif listEmpty(eqn.indices) then
        members := (iter, cref) :: members;
      else
        for part in Resizable.boxes(eqn.indices, Iterator.sizes(iter, true)) loop
          o_iter := Resizable.restrictIterator(iter, part);
          if isNone(o_iter) then
            ok := false;
            return;
          end if;
          members := (Util.getOption(o_iter), cref) :: members;
        end for;
      end if;
    end sparsityAddSliceMembers;

    function sparsityPositions
      "the flat positions (zero based) of the elements of a cref in the iterations, -1 for
      elements that are no literal element"
      input Iterator iter;
      input ComponentRef cref;
      input PositionCache cache;
      output list<Integer> positions;
    protected
      CachedPositions cached = UnorderedMap.getOrDefault(cref, cache, {});
      list<ComponentRef> names, cached_names;
    algorithm
      (names, _, _) := Iterator.getFrames(iter);
      for tpl in cached loop
        // the cref uses the iterator names, Iterator.isEqual does not compare them
        (cached_names, _, _) := Iterator.getFrames(Util.tuple21(tpl));
        if Iterator.isEqual(Util.tuple21(tpl), iter) and List.isEqualOnTrue(cached_names, names, ComponentRef.isEqual) then
          positions := Util.tuple22(tpl);
          return;
        end if;
      end for;
      positions := sparsityElementPositions(iter, cref);
      UnorderedMap.add(cref, (iter, positions) :: cached, cache);
    end sparsityPositions;

    function sparsityElementPositions
      input Iterator iter;
      input ComponentRef cref;
      output list<Integer> positions = {};
    protected
      Option<UnorderedMap<ComponentRef, Expression>> values;
    algorithm
      if Iterator.isEmpty(iter) then
        positions := sparsityPosition(cref) :: positions;
        return;
      end if;
      for idx in 0:Iterator.size(iter, true) - 1 loop
        values := Resizable.pointValues(iter, idx);
        positions := (match values
          local
            UnorderedMap<ComponentRef, Expression> value_map;
          case SOME(value_map) then sparsityPosition(Resizable.bindCref(cref, value_map));
          else -1;
        end match) :: positions;
      end for;
    end sparsityElementPositions;

    function sparsityPosition
      "the flat position (zero based, last dimension fastest) of an element, -1 if it is no literal element"
      input ComponentRef cref;
      output Integer pos = 0;
    protected
      list<Subscript> subs = ComponentRef.subscriptsAllFlat(cref);
      list<Integer> sizes = {};
      Integer value;
    algorithm
      for part in ComponentRef.toListReverse(ComponentRef.stripSubscriptsAll(cref)) loop
        sizes := listAppend(sizes, list(Dimension.size(d, true) for d in Type.arrayDims(ComponentRef.nodeType(part))));
      end for;
      if listLength(subs) <> listLength(sizes) then
        pos := -1;
        return;
      end if;
      for tpl in List.zip(subs, sizes) loop
        pos := match Util.tuple21(tpl)
          case Subscript.INDEX(index = Expression.INTEGER(value)) then pos * Util.tuple22(tpl) + value - 1;
          else -1;
        end match;
        if pos < 0 then
          return;
        end if;
      end for;
    end sparsityPosition;

    function sparsityVirtualDep
      "how a dependency on a variable of a virtual loop is resolved, see VirtualDep"
      input ComponentRef cref;
      input Iterator iter "the iterator of the equation using cref";
      input UnorderedSet<ComponentRef> virtual_vars;
      input UnorderedMap<ComponentRef, Positions> partial_vars;
      input PositionCache cache;
      output VirtualDep vdep = VirtualDep.NO;
    protected
      ComponentRef name = ComponentRef.stripSubscriptsAll(cref);
      Positions positions;
      list<Integer> own;
      Boolean any_in, any_out;
    algorithm
      if UnorderedSet.contains(name, virtual_vars) then
        vdep := VirtualDep.ONLY;
      elseif UnorderedMap.contains(name, partial_vars) then
        positions := UnorderedMap.getSafe(name, partial_vars, sourceInfo());
        own := sparsityPositions(iter, cref, cache);
        if listEmpty(own) or List.contains(own, -1, intEq) then
          vdep := VirtualDep.BOTH;
        else
          any_in := List.any(own, function UnorderedSet.contains(set = positions));
          any_out := not List.all(own, function UnorderedSet.contains(set = positions));
          vdep := if any_in and any_out then VirtualDep.BOTH elseif any_in then VirtualDep.ONLY else VirtualDep.NO;
        end if;
      end if;
    end sparsityVirtualDep;

    function sparsityTemplateIterators
      "the boxes of the iterations a sliced component solves, the iterator itself if it solves all"
      input StrongComponent comp;
      input Iterator iter;
      output list<Iterator> iters = {iter};
    protected
      list<Integer> indices;
    algorithm
      if Iterator.isEmpty(iter) then
        return;
      end if;
      indices := match StrongComponent.removeAlias(comp)
        local
          Slice<EquationPointer> eqn_slice;
        case StrongComponent.SLICED_COMPONENT(eqn = eqn_slice) then eqn_slice.indices;
        case StrongComponent.GENERIC_COMPONENT(eqn = eqn_slice) then eqn_slice.indices;
        else {};
      end match;
      if not listEmpty(indices) then
        iters := sparsityBoxIterators(iter, indices);
      end if;
    end sparsityTemplateIterators;

    function sparsityBoxIterators
      "the iterator restricted to the boxes of the given iterations, the iterator itself if they are none"
      input Iterator iter;
      input list<Integer> indices;
      output list<Iterator> iters = {};
    protected
      Option<Iterator> o_iter;
    algorithm
      for part in Resizable.boxes(indices, Iterator.sizes(iter, true)) loop
        o_iter := Resizable.restrictIterator(iter, part);
        if isNone(o_iter) then
          iters := {iter};
          return;
        end if;
        iters := Util.getOption(o_iter) :: iters;
      end for;
      iters := listReverse(iters);
    end sparsityBoxIterators;

    function sparsityIsLoopComp
      input StrongComponent comp;
      input StrongComponent loop_comp;
      input list<StrongComponent> inner_comps;
      output Boolean b = referenceEq(comp, loop_comp) or List.any(inner_comps, function sparsityCompRefEq(c1 = comp));
    end sparsityIsLoopComp;

    function sparsityCompRefEq
      input StrongComponent c1;
      input StrongComponent c2;
      output Boolean b = referenceEq(c1, c2);
    end sparsityCompRefEq;

    function sparsityLoopEquations
      "the residual equations of an algebraic loop and the equations of its inner components"
      input StrongComponent comp;
      output list<Pointer<Equation>> eqns;
    algorithm
      eqns := listAppend(StrongComponent.getEquations(comp), List.flatten(list(StrongComponent.getEquations(c) for c in sparsityInnerComps(comp))));
    end sparsityLoopEquations;

    function sparsityLoopRowDeps
      "the seeds of the resolved dependencies of a row of an algebraic loop"
      input list<LocalDep> local_deps;
      input UnorderedSet<ComponentRef> own_iters;
      input UnorderedMap<ComponentRef, list<ComponentRef>> seed_elements;
      input UnorderedMap<ComponentRef, ComponentRef> diff_map;
      input UnorderedSet<ComponentRef> seed_set;
      output UnorderedMap<ComponentRef, Dependency> dep_map = UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
      output UnorderedSet<ComponentRef> rep_set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    algorithm
      sparsityAddSeedDeps(local_deps, own_iters, seed_elements, diff_map, seed_set, dep_map, rep_set);
      sparsityRemoveCovered(dep_map, rep_set);
    end sparsityLoopRowDeps;

    function sparsityLoopRow
      "The virtual variables of the row of an equation of an algebraic loop: its own variables
      of the loop, with all iterators of the equation if there are some. All variables of an
      equation are in the same block of the loop. Elements of partial variables are rows only if
      they are in the loop for all iterations of the row."
      input UnorderedMap<ComponentRef, Dependency> dep_map;
      input UnorderedSet<ComponentRef> loop_vars;
      input list<ComponentRef> iter_names;
      input Iterator row_iter;
      input UnorderedSet<ComponentRef> virtual_vars;
      input UnorderedMap<ComponentRef, Positions> partial_vars;
      input PositionCache cache;
      output list<ComponentRef> rows = {};
    protected
      list<ComponentRef> own, full;
      ComponentRef name;
    algorithm
      own := list(c for c guard UnorderedSet.contains(ComponentRef.stripSubscriptsAll(c), loop_vars) in UnorderedMap.keyList(dep_map));
      full := list(c for c guard List.all(iter_names, function sparsityCrefHasIteratorNamed(cref = c)) in own);
      for c in (if listEmpty(full) then own else full) loop
        name := ComponentRef.stripSubscriptsAll(sparsityRealCref(c));
        if UnorderedSet.contains(name, virtual_vars) or sparsityInLoop(sparsityRealCref(c), row_iter, UnorderedMap.get(name, partial_vars), cache) then
          rows := c :: rows;
        end if;
      end for;
    end sparsityLoopRow;

    function sparsityRealCref
      "the variable of a virtual variable"
      input ComponentRef virtual;
      output ComponentRef cref = ComponentRef.stripFirst(virtual);
    end sparsityRealCref;

    function sparsityInLoop
      "true if all elements of the cref in the iterations are loop elements"
      input ComponentRef cref;
      input Iterator iter;
      input Option<Positions> positions;
      input PositionCache cache;
      output Boolean b = false;
    algorithm
      if isSome(positions) and not UnorderedSet.isEmpty(Util.getOption(positions)) then
        b := List.all(sparsityPositions(iter, cref, cache), function UnorderedSet.contains(set = Util.getOption(positions)));
      end if;
    end sparsityInLoop;

    function sparsityCrefHasIteratorNamed
      input ComponentRef iter;
      input ComponentRef cref;
      output Boolean b = List.any(list(Expression.containsCref(Subscript.toExp(s), iter) for s guard(not Subscript.isWhole(s)) in ComponentRef.subscriptsAllFlat(cref)), Util.id);
    end sparsityCrefHasIteratorNamed;

    function sparsityForElements
      "the elements a for-equation of records or tuples solves, e.g. r.a[i] and r.b[i] for
      r[i] = f(x[i]), so that they have the iterators of its dependencies"
      input StrongComponent comp;
      input output list<ComponentRef> crefs;
    protected
      list<ComponentRef> lhs;
    algorithm
      lhs := match StrongComponent.removeAlias(comp)
        local
          Slice<EquationPointer> eqn;
        case StrongComponent.MULTI_COMPONENT(eqn = eqn) then match Pointer.access(Slice.getT(eqn))
          local
            Equation body;
          case Equation.FOR_EQUATION(body = {body}) then match body
            case Equation.RECORD_EQUATION() then UnorderedSet.toList(Expression.extractCrefs(body.lhs));
            case Equation.ARRAY_EQUATION()  then UnorderedSet.toList(Expression.extractCrefs(body.lhs));
            case Equation.SCALAR_EQUATION() then UnorderedSet.toList(Expression.extractCrefs(body.lhs));
            else {};
          end match;
          else {};
        end match;
        else {};
      end match;
      if not listEmpty(lhs) then
        crefs := list(sparsityForElement(c, lhs) for c in crefs);
      end if;
    end sparsityForElements;

    function sparsityForElement
      input output ComponentRef cref;
      input list<ComponentRef> lhs;
    protected
      ComponentRef stripped;
    algorithm
      for c in lhs loop
        stripped := ComponentRef.stripSubscriptsAll(c);
        if ComponentRef.isEqual(stripped, cref) then
          cref := c;
          return;
        elseif ComponentRef.isCref(ComponentRef.rest(cref)) and ComponentRef.isEqual(stripped, ComponentRef.rest(cref)) then
          cref := ComponentRef.mergeSubscripts(ComponentRef.subscriptsAllFlat(c), cref);
          return;
        end if;
      end for;
    end sparsityForElement;

    function sparsityLoopSolved
      "the elements an algebraic loop solves of the given variables, other elements can be solved
      elsewhere. The variables themselves for other components and for resizable arrays (their
      literal positions are only those at the analysis sizes)."
      input StrongComponent comp;
      input list<ComponentRef> crefs;
      output list<ComponentRef> solved;
    protected
      list<ComponentRef> resizable, fixed;
    algorithm
      if StrongComponent.isAlgebraicLoop(comp) then
        (resizable, fixed) := List.splitOnTrue(crefs, sparsityIsResizable);
        solved := listAppend(resizable, list(c for c guard List.contains(fixed, ComponentRef.stripSubscriptsAll(c), ComponentRef.isEqual)
          in StrongComponent.getSolvedCrefs(comp)));
      else
        solved := crefs;
      end if;
    end sparsityLoopSolved;

    function sparsityIsResizable
      "true if the variable of the cref has a resizable dimension"
      input ComponentRef cref;
      output Boolean b = Flags.getConfigBool(Flags.RESIZABLE_ARRAYS) and
        Type.isResizable(ComponentRef.getSubscriptedType(ComponentRef.stripSubscriptsAll(cref)));
    end sparsityIsResizable;

    function sparsityAddIterationArrays
      "adds the whole iteration variables of an algebraic loop"
      input StrongComponent comp;
      input UnorderedSet<ComponentRef> set;
    algorithm
      () := match StrongComponent.removeAlias(comp)
        local
          list<Slice<VariablePointer>> iteration_vars;
        case StrongComponent.ALGEBRAIC_LOOP(strict = NBTearing.TEARING_SET(iteration_vars = iteration_vars)) algorithm
          for slice in iteration_vars loop
            if listEmpty(slice.indices) then
              UnorderedSet.add(BVariable.getVarName(Slice.getT(slice)), set);
            end if;
          end for;
        then ();
        else ();
      end match;
    end sparsityAddIterationArrays;

    function sparsityInnerSlices
      "the equation slices of the sliced inner components of an algebraic loop"
      input StrongComponent comp;
      output list<Slice<EquationPointer>> slices = {};
    algorithm
      for c in sparsityInnerComps(comp) loop
        slices := match c
          case StrongComponent.SLICED_COMPONENT() then c.eqn :: slices;
          case StrongComponent.RESIZABLE_COMPONENT() then c.eqn :: slices;
          case StrongComponent.GENERIC_COMPONENT() then c.eqn :: slices;
          else slices;
        end match;
      end for;
    end sparsityInnerSlices;

    function sparsityInnerComps
      "the inner components of an algebraic loop"
      input StrongComponent comp;
      output list<StrongComponent> comps;
    algorithm
      comps := match StrongComponent.removeAlias(comp)
        local
          array<StrongComponent> inner_comps;
        case StrongComponent.ALGEBRAIC_LOOP(strict = NBTearing.TEARING_SET(innerEquations = inner_comps)) then arrayList(inner_comps);
        else {};
      end match;
    end sparsityInnerComps;

    function sparsityElementwise
      "An array equation (or the array body of a for-equation) whose array occurrences are all
      elementwise (regular dependencies), e.g. y = (x[1:n-1] - x[2:n]) * k, is the for-equation
      over its elements: y[i] = (x[i] - x[1 + i]) * k. Returns that iterator (an additional frame
      of a for-equation), the dependencies subscripted with it (x[2:n] -> x[1 + i], x -> x[i]),
      the original cref of every rewritten dependency and the solved variables subscripted with
      it (rows and templates for inner equations, see sparsityTemplateDeps), so that rows and
      inner dependencies are elementwise instead of depending on whole slices. Only
      one-dimensional bodies are handled. Anything else returns the inputs unchanged."
      input Equation eqn;
      input output Iterator iter;
      input output UnorderedMap<ComponentRef, Dependency> deps;
      output UnorderedMap<ComponentRef, ComponentRef> origins = UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
      output list<ComponentRef> templates = {};
      input list<ComponentRef> solved;
    protected
      Dimension dim;
      ComponentRef iter_cref, cref;
      Expression iter_exp;
      Dependency dep;
      Boolean ok;
      UnorderedMap<ComponentRef, Dependency> new_deps;
      Equation body;
    algorithm
      body := match eqn
        case Equation.FOR_EQUATION(body = {body}) then body;
        else eqn;
      end match;
      (ok, dim) := match body
        case Equation.ARRAY_EQUATION(ty = Type.ARRAY(dimensions = {dim})) guard(isNone(body.recordSize)) then (true, dim);
        else (false, Dimension.UNKNOWN());
      end match;
      if not ok or listEmpty(solved) or not List.all(solved, sparsityIsIndexed1D) then
        return;
      end if;

      // the iterators of equations are numbered per equation ($i1, ...), an element frame needs another name
      iter_cref := BackendDAE.lowerIteratorCref(ComponentRef.makeIterator(InstNode.newIterator("$el", Type.INTEGER(), sourceInfo()), Type.INTEGER()));
      iter_exp := Expression.fromCref(iter_cref);
      new_deps := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
      for tpl in UnorderedMap.toList(deps) loop
        (cref, dep) := tpl;
        if Type.isArray(ComponentRef.getSubscriptedType(cref)) then
          (cref, ok) := sparsityElementCref(cref, dep, iter_exp);
          if not ok then
            break;
          end if;
          UnorderedMap.add(cref, Util.tuple21(tpl), origins);
          dep := Dependency.DEPENDENCY(arrayCreate(arrayLength(dep.skips), {}), {});
        end if;
        UnorderedMap.add(cref, dep, new_deps);
      end for;
      // return after the loop, not inside it: the Rust port moves deps into the loop
      if not ok then
        origins := UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
        return;
      end if;

      deps := new_deps;
      templates := list(ComponentRef.mergeSubscripts({Subscript.INDEX(iter_exp)}, c, true) for c in solved);
      iter := Iterator.addFrames(iter, {(iter_cref, Expression.RANGE(Type.ARRAY(Type.INTEGER(), {dim}), Expression.INTEGER(1), NONE(), Dimension.sizeExp(dim)), NONE())});
    end sparsityElementwise;

    function sparsityResolveLookups
      "Lookups in integer literal tables stay array based, the generated pattern code evaluates
      them per row: x[{a, a + 1, ..., b}[e]] -> x[a - 1 + e], x[{3, 2, 5}[e]] -> x[if 1 <= e and
      e <= 3 then {3, 2, 5}[e] else 0]. The bound index e of an inner equation can be outside of
      the table for some rows (e.g. i - 1 for i = 1), index 0 is no element. Any other subscript
      that indexes an expression gives the whole variable."
      input output ComponentRef cref;
    protected
      list<Subscript> subs;
      Boolean ok = true;
    algorithm
      if not ComponentRef.hasSubscripts(cref) or listLength(ComponentRef.subscriptsAllFlat(cref)) <> listLength(ComponentRef.getSubscripts(cref)) then
        return;
      end if;
      subs := list(match s
          local
            Expression e;
          case Subscript.INDEX(index = e) guard(Expression.contains(e, Expression.isSubscriptedExp)) algorithm
            e := Expression.map(e, sparsityResolveLookup);
            ok := ok and not Expression.contains(e, sparsityIsForeignLookup);
          then Subscript.INDEX(sparsitySimplify(e));
          else s;
        end match for s in ComponentRef.getSubscripts(cref));
      cref := if ok then ComponentRef.setSubscripts(subs, cref) else ComponentRef.stripSubscriptsAll(cref);
    end sparsityResolveLookups;

    function sparsityResolveLookup
      "see sparsityResolveLookups"
      input output Expression exp;
    protected
      list<Expression> elems;
      array<Expression> e_arr;
      Integer n;
      Expression index, cond;
    algorithm
      exp := match exp
        case Expression.SUBSCRIPTED_EXP(exp = Expression.ARRAY(elements = e_arr), subscripts = {Subscript.INDEX(index = index)})
          guard(Array.all(e_arr, Expression.isInteger)) algorithm
          elems := arrayList(e_arr);
          n := listLength(elems);
          if sparsityIsUnitRange(elems) then
            exp := sparsitySimplify(Expression.MULTARY({Expression.INTEGER(Expression.integerValue(listHead(elems))), index},
              {Expression.INTEGER(1)}, Operator.makeAdd(Type.INTEGER())));
          elseif Expression.isInteger(index) then
            n := Expression.integerValue(index);
            exp := if n >= 1 and n <= listLength(elems) then listGet(elems, n) else Expression.INTEGER(0);
          else
            cond := Expression.LBINARY(
              Expression.RELATION(Expression.INTEGER(1), Operator.makeLessEq(Type.INTEGER()), index, -1),
              Operator.makeAnd(Type.BOOLEAN()),
              Expression.RELATION(index, Operator.makeLessEq(Type.INTEGER()), Expression.INTEGER(n), -1));
            exp := Expression.IF(Type.INTEGER(), cond, Expression.SUBSCRIPTED_EXP(exp.exp, exp.subscripts, exp.ty, exp.split), Expression.INTEGER(0));
          end if;
        then exp;
        else exp;
      end match;
    end sparsityResolveLookup;

    function sparsityIsForeignLookup
      "a lookup in anything but an integer literal table"
      input Expression exp;
      output Boolean b;
    protected
      array<Expression> e_arr;
    algorithm
      b := match exp
        case Expression.SUBSCRIPTED_EXP(exp = Expression.ARRAY(elements = e_arr)) then not Array.all(e_arr, Expression.isInteger);
        case Expression.SUBSCRIPTED_EXP() then true;
        else false;
      end match;
    end sparsityIsForeignLookup;

    function sparsityIsUnitRange
      input list<Expression> elems;
      output Boolean b = not listEmpty(elems);
    protected
      Integer next;
    algorithm
      if not b or not Expression.isInteger(listHead(elems)) then
        b := false;
        return;
      end if;
      next := Expression.integerValue(listHead(elems));
      for e in elems loop
        if not (Expression.isInteger(e) and Expression.integerValue(e) == next) then
          b := false;
          return;
        end if;
        next := next + 1;
      end for;
    end sparsityIsUnitRange;

    function sparsityTemplateKey
      "the element of a solved variable an elementwise array equation solves (see
      sparsityElementwise), else the variable. A whole array as key can not be matched
      with the subscripts of other equations."
      input ComponentRef cref;
      input list<ComponentRef> templates;
      output ComponentRef key = cref;
    algorithm
      for t in templates loop
        if ComponentRef.isEqual(ComponentRef.stripSubscriptsAll(t), ComponentRef.stripSubscriptsAll(cref)) then
          key := t;
          return;
        end if;
      end for;
    end sparsityTemplateKey;

    function sparsityIsIndexed1D
      "a one-dimensional array whose other dimensions are indexed, e.g. x or c[i].x"
      input ComponentRef cref;
      output Boolean b = List.all(ComponentRef.subscriptsAllFlat(cref), Subscript.isIndex)
        and Type.dimensionCount(ComponentRef.getSubscriptedType(cref)) == 1;
    end sparsityIsIndexed1D;

    function sparsityElementCref
      "x -> x[i], x[a:b] -> x[a - 1 + i], c[j].x -> c[j].x[i] for a one-dimensional elementwise occurrence"
      input output ComponentRef cref;
      input Dependency dep;
      input Expression iter_exp;
      output Boolean ok = false;
    algorithm
      if Type.dimensionCount(ComponentRef.getSubscriptedType(cref)) <> 1 or List.any(dep.kinds, Dependency.isReductionKind) then
        return;
      end if;
      if List.all(ComponentRef.subscriptsAllFlat(cref), Subscript.isIndex) then
        cref := ComponentRef.mergeSubscripts({Subscript.INDEX(iter_exp)}, cref, true);
      else
        cref := ComponentRef.mapSubscripts(cref, function sparsityElementSubscript(iter_exp = iter_exp), true);
      end if;
      ok := List.all(ComponentRef.subscriptsAllFlat(cref), Subscript.isIndex);
    end sparsityElementCref;

    function sparsityElementSubscript
      input output Subscript sub;
      input Expression iter_exp;
    algorithm
      sub := match sub
        local
          Expression start;
        case Subscript.WHOLE() then Subscript.INDEX(iter_exp);
        case Subscript.SLICE(slice = Expression.RANGE(start = start, step = NONE())) then Subscript.INDEX(
          sparsitySimplify(Expression.MULTARY({start, iter_exp}, {Expression.INTEGER(1)}, Operator.makeAdd(Type.INTEGER()))));
        case Subscript.SLICE(slice = Expression.RANGE(start = start, step = SOME(Expression.INTEGER(1)))) then Subscript.INDEX(
          sparsitySimplify(Expression.MULTARY({start, iter_exp}, {Expression.INTEGER(1)}, Operator.makeAdd(Type.INTEGER()))));
        else sub;
      end match;
    end sparsityElementSubscript;

    type LoopDimMap = tuple<Integer, Expression> "dimension of the block frame (0: fixed index) and offset or fixed index";
    type LoopMap = list<LoopDimMap>;

    function sparsityLoopBlocks
      "sparsityLoopBlocksKeep with all frame dimensions, else with fewer leading ones, e.g. the
      blocks of an array of networks are the networks, with the elements of each one coupled."
      input StrongComponent comp;
      input list<ComponentRef> var_crefs;
      input array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      input UnorderedMap<ComponentRef, Integer> index_map;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_map;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_keys;
      input UnorderedMap<ComponentRef, UnorderedSet<ComponentRef>> inner_sets;
      input Templates template_map;
      input UnorderedMap<ComponentRef, SliceAliases> slice_map;
      input UnorderedMap<ComponentRef, list<ComponentRef>> seed_elements;
      output Boolean success;
      output Iterator block_iter;
      output list<ComponentRef> block_keys;
      output UnorderedMap<ComponentRef, Dependency> block_seeds;
    protected
      Integer n;
    algorithm
      (success, block_iter, block_keys, block_seeds, n) := sparsityLoopBlocksKeep(comp, var_crefs, dependencies, index_map,
        seed_set, inner_map, inner_keys, inner_sets, template_map, slice_map, seed_elements, 0);
      for keep in n - 1:-1:1 loop
        if success then
          return;
        end if;
        (success, block_iter, block_keys, block_seeds) := sparsityLoopBlocksKeep(comp, var_crefs, dependencies, index_map,
          seed_set, inner_map, inner_keys, inner_sets, template_map, slice_map, seed_elements, keep);
      end for;
    end sparsityLoopBlocks;

    function sparsityLoopBlocksKeep
      "An algebraic loop of for-equations is a set of independent blocks if every loop variable
      occurs with the same shift relative to the block (the frame of the residual): each frame
      dimension of an equation is a shifted block dimension (j_p = i_k + d) or fixed (j_p = 1), such
      that each occurrence v[j + o] gives the same index map of v in the block, and fixed subscripts
      (v[i, 1]) are equal. Then every loop variable element of block i depends on the seeds of all
      equations of block i only.
      Adds the templates of the loop variables and returns true, false (nothing added) if the
      shifts are not consistent, e.g. v[i] and v[i + 1] in one block."
      input StrongComponent comp;
      input list<ComponentRef> var_crefs;
      input array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      input UnorderedMap<ComponentRef, Integer> index_map;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_map;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_keys;
      input UnorderedMap<ComponentRef, UnorderedSet<ComponentRef>> inner_sets;
      input Templates template_map;
      input UnorderedMap<ComponentRef, SliceAliases> slice_map;
      input UnorderedMap<ComponentRef, list<ComponentRef>> seed_elements;
      input Integer keep "the leading block dimensions that tell the blocks apart, the others are
        whole in a block (shifts do not matter); 0 for all";
      output Boolean success = false;
      output Iterator block_iter = Iterator.EMPTY() "the frame of the blocks";
      output list<ComponentRef> block_keys = {} "the loop variables in the block frame";
      output UnorderedMap<ComponentRef, Dependency> block_seeds = UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
      output Integer n = 0 "the block dimensions";
    protected
      list<Pointer<Equation>> eqns;
      UnorderedSet<ComponentRef> loop_vars = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
      list<tuple<ComponentRef, list<ComponentRef>, list<ComponentRef>, list<ComponentRef>>> infos = {} "name, frame iterators, loop var occurrences, other dependencies";
      UnorderedMap<ComponentRef, Iterator> eqn_iters = UnorderedMap.new<Iterator>(ComponentRef.hash, ComponentRef.isEqual);
      UnorderedMap<ComponentRef, LoopMap> shifts = UnorderedMap.new<LoopMap>(ComponentRef.hash, ComponentRef.isEqual) "frame transforms of the equations";
      UnorderedMap<ComponentRef, list<LoopDimMap>> maps = UnorderedMap.new<LoopMap>(ComponentRef.hash, ComponentRef.isEqual);
      UnorderedMap<ComponentRef, ComponentRef> keys = UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual);
      list<ComponentRef> block_iters, frame, occs, others, seeds = {}, deps;
      ComponentRef eqn_name, stripped;
      Integer eqn_index, kept;
      array<Option<LoopDimMap>> ds;
      Boolean found;
      list<Expression> frame_ranges;
      list<Option<Iterator>> frame_maps;
      Iterator iter;
      Boolean changed, ok;
      Dependency dep;
      LoopMap d;
      Option<LoopMap> od;
      list<LoopDimMap> m;
      UnorderedSet<ComponentRef> own_iters;
      array<StrongComponent> inner_comps;
    algorithm
      for v in var_crefs loop
        UnorderedSet.add(ComponentRef.stripSubscriptsAll(v), loop_vars);
      end for;

      // residual equations first, the first one defines the block frame
      () := match StrongComponent.removeAlias(comp)
        case StrongComponent.ALGEBRAIC_LOOP(strict = NBTearing.TEARING_SET(innerEquations = inner_comps)) algorithm
          eqns := List.flatten(list(StrongComponent.getEquations(c) for c in inner_comps));
          eqns := listAppend(StrongComponent.getEquations(comp), eqns);
        then ();
        else algorithm return; then ();
      end match;
      for eqn in eqns loop
        eqn_name := Equation.getEqnName(eqn);
        if not UnorderedMap.contains(eqn_name, index_map) then return; end if;
        eqn_index := UnorderedMap.getSafe(eqn_name, index_map, sourceInfo());
        iter := Equation.getForIterator(Pointer.access(eqn));
        (frame, _, _) := Iterator.getFrames(iter);
        if listEmpty(frame) then return; end if;
        (occs, others) := List.splitOnTrue(UnorderedMap.keyList(dependencies[eqn_index]),
          function sparsityInSet(set = loop_vars));
        infos := (eqn_name, frame, occs, others) :: infos;
        UnorderedMap.add(eqn_name, iter, eqn_iters);
      end for;
      infos := listReverse(infos);
      (_, block_iters, _, _) := listHead(infos);
      block_iter := UnorderedMap.getSafe(Util.tuple41(listHead(infos)), eqn_iters, sourceInfo());
      n := listLength(block_iters);
      kept := if keep > 0 and keep < n then keep else n;
      UnorderedMap.add(Util.tuple41(listHead(infos)), list((k, Expression.INTEGER(0)) for k in 1:n), shifts);

      // propagate the shifts of the equations and the index maps of the loop variables
      changed := true;
      while changed loop
        changed := false;
        for info in infos loop
          (eqn_name, frame, occs, _) := info;
          od := UnorderedMap.get(eqn_name, shifts);
          if isNone(od) then
            ds := arrayCreate(listLength(frame), NONE());
            found := false;
            for c in occs loop
              if UnorderedMap.contains(ComponentRef.stripSubscriptsAll(c), maps) then
                ok := sparsityLoopShift(c, frame, UnorderedMap.getSafe(ComponentRef.stripSubscriptsAll(c), maps, sourceInfo()), kept, kept < n, ds);
                if not ok then return; end if;
                found := true;
              end if;
            end for;
            if found then
              // a dimension no occurrence fixes is free in the block
              if Array.any(ds, isNone) and kept == n then return; end if;
              d := list(Util.getOptionOrDefault(o, (n, Expression.INTEGER(0))) for o in ds);
              UnorderedMap.add(eqn_name, d, shifts);
              od := SOME(d);
              changed := true;
            end if;
          end if;
          if isSome(od) then
            SOME(d) := od;
            for c in occs loop
              (ok, m) := sparsityLoopMap(c, frame, d, kept);
              if not ok then return; end if;
              stripped := ComponentRef.stripSubscriptsAll(c);
              if UnorderedMap.contains(stripped, maps) then
                (ok, m) := sparsityLoopMapMerge(m, UnorderedMap.getSafe(stripped, maps, sourceInfo()), kept);
                if not ok then return; end if;
                UnorderedMap.add(stripped, m, maps);
              else
                UnorderedMap.add(stripped, m, maps);
                UnorderedMap.add(stripped, sparsityLoopToBlock(c, frame, d, block_iters, kept), keys);
                changed := true;
              end if;
            end for;
          end if;
        end for;
      end while;
      // every equation is placed and every loop variable has a map
      if List.any(list(not UnorderedMap.contains(Util.tuple41(i), shifts) for i in infos), Util.id)
         or List.any(list(not UnorderedMap.contains(v, maps) for v in UnorderedSet.toList(loop_vars)), Util.id) then
        return;
      end if;

      // the seeds of the block: the other dependencies of all equations in the block frame
      for info in infos loop
        (eqn_name, frame, _, others) := info;
        d := UnorderedMap.getSafe(eqn_name, shifts, sourceInfo());
        own_iters := UnorderedSet.fromList(frame, ComponentRef.hash, ComponentRef.isEqual);
        for c in others loop
          dep := UnorderedMap.getSafe(c, dependencies[UnorderedMap.getSafe(eqn_name, index_map, sourceInfo())], sourceInfo());
          deps := sparsityLoopResolve(c, seed_set, inner_map, template_map, slice_map, UnorderedMap.getSafe(eqn_name, eqn_iters, sourceInfo()), inner_keys);
          deps := List.flatten(list(sparsityExpandForeignIterators(x, own_iters, seed_elements) for x in deps));
          for x in deps loop
            if sparsityInSet(x, seed_set) or UnorderedSet.contains(x, seed_set) then
              stripped := sparsityLoopToBlock(x, frame, d, block_iters, kept);
              seeds := stripped :: seeds;
              UnorderedMap.add(stripped, dep, block_seeds);
            end if;
          end for;
        end for;
      end for;
      seeds := UnorderedSet.unique_list(seeds, ComponentRef.hash, ComponentRef.isEqual);
      if kept < n then
        (block_iters, frame_ranges, frame_maps) := Iterator.getFrames(block_iter);
        block_iter := Iterator.fromFrames(List.firstN(List.zip3(block_iters, frame_ranges, frame_maps), kept));
      end if;

      for v in UnorderedSet.toList(loop_vars) loop
        sparsityAddInner(v, list(if sparsityCrefHasIterator(c) then ComponentRef.stripSubscriptsAll(c) else c for c in seeds), inner_map, inner_keys, inner_sets);
        sparsityAddTemplate(UnorderedMap.getSafe(v, keys, sourceInfo()), seeds, template_map);
        block_keys := UnorderedMap.getSafe(v, keys, sourceInfo()) :: block_keys;
      end for;
      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print("[sparsityLoopBlocks] independent blocks " + List.toString(list(UnorderedMap.getSafe(v, keys, sourceInfo()) for v in UnorderedSet.toList(loop_vars)), ComponentRef.toString)
          + " depend on " + List.toString(seeds, ComponentRef.toString) + "\n");
      end if;
      success := true;
    end sparsityLoopBlocksKeep;

    function sparsityInSet
      input ComponentRef cref;
      input UnorderedSet<ComponentRef> set;
      output Boolean b = UnorderedSet.contains(ComponentRef.stripSubscriptsAll(cref), set);
    end sparsityInSet;

    function sparsityLoopSub
      "(frame dimension, offset) of an iterator subscript i_k + o, (0, e) of a subscript without iterators"
      input Subscript sub;
      input list<ComponentRef> frame;
      output Boolean ok = false;
      output LoopDimMap dim = (0, Expression.INTEGER(0));
    protected
      Expression e, offset;
      ComponentRef iter;
      Boolean negated;
      Integer k;
    algorithm
      () := match sub
        case Subscript.INDEX(index = e) algorithm
          if not sparsityHasIterator(e) then
            ok := true;
            dim := (0, sparsitySimplify(e));
          else
            (ok, iter, offset, negated) := sparsityIteratorOffset(e);
            k := List.positionOnTrue(frame, function ComponentRef.isEqual(cref2 = iter));
            ok := ok and not negated and k > 0;
            dim := (k, sparsitySimplify(offset));
          end if;
        then ();
        else ();
      end match;
    end sparsityLoopSub;

    function sparsityLoopMap
      "the index map of an occurrence in an equation with the frame transform d"
      input ComponentRef cref;
      input list<ComponentRef> frame;
      input LoopMap d;
      input Integer keep "block dimensions after it have no offsets";
      output Boolean ok = true;
      output list<LoopDimMap> map = {};
    protected
      Boolean b;
      LoopDimMap dim;
    algorithm
      for sub in ComponentRef.subscriptsAllFlat(cref) loop
        (b, dim) := sparsityLoopSub(sub, frame);
        if not b then
          ok := false;
          return;
        end if;
        if Util.tuple21(dim) > 0 then
          // j_p + o with j_p = i_k + c or j_p = c
          dim := (Util.tuple21(listGet(d, Util.tuple21(dim))), sparsitySimplify(Expression.MULTARY(
            {Util.tuple22(dim), Util.tuple22(listGet(d, Util.tuple21(dim)))}, {}, Operator.makeAdd(Type.INTEGER()))));
          if Util.tuple21(dim) > keep then
            dim := (Util.tuple21(dim), Expression.INTEGER(0));
          end if;
        end if;
        map := dim :: map;
      end for;
      map := listReverse(map);
    end sparsityLoopMap;

    function sparsityLoopShift
      "the frame transform of an equation from an occurrence and the index map of its variable"
      input ComponentRef cref;
      input list<ComponentRef> frame;
      input list<LoopDimMap> map;
      input Integer keep "block dimensions after it have no offsets";
      input Boolean wholeDims "true if some block dimensions are whole in a block";
      input array<Option<LoopDimMap>> ds "the transform of the frame dimensions, updated";
      output Boolean ok = true;
    protected
      LoopDimMap target, entry;
      list<Subscript> subs = ComponentRef.subscriptsAllFlat(cref);
      Boolean b;
      LoopDimMap dim;
      Expression shift;
    algorithm
      if listLength(subs) <> listLength(map) then
        ok := false;
        return;
      end if;
      for tpl in List.zip(subs, map) loop
        (b, dim) := sparsityLoopSub(Util.tuple21(tpl), frame);
        target := Util.tuple22(tpl);
        if not b then
          ok := false;
          return;
        end if;
        if Util.tuple21(dim) > 0 and wholeDims and Util.tuple21(target) == 0 then
          // the fixed index may be of a whole dimension, the dimension stays open
          ok := true;
        elseif Util.tuple21(dim) > 0 then
          // j_p + o = i_k + c (or the fixed index c): j_p = i_k + c - o (or c - o)
          shift := if Util.tuple21(target) > keep then Expression.INTEGER(0)
            else sparsitySimplify(Expression.BINARY(Util.tuple22(target), Operator.makeSub(Type.INTEGER()), Util.tuple22(dim)));
          entry := (Util.tuple21(target), shift);
          if isSome(ds[Util.tuple21(dim)]) and not (Util.tuple21(target) > keep and Util.tuple21(Util.getOption(ds[Util.tuple21(dim)])) > keep) then
            if not sparsityLoopMapEqual({Util.getOption(ds[Util.tuple21(dim)])}, {entry}) then
              ok := false;
              return;
            end if;
          end if;
          arrayUpdate(ds, Util.tuple21(dim), SOME(entry));
        elseif Util.tuple21(target) <= keep and not sparsityLoopMapEqual({dim}, {target}) then
          // a fixed subscript has to address the same fixed index, unless the dimension is whole in a block
          ok := false;
          return;
        end if;
      end for;
    end sparsityLoopShift;

    function sparsityLoopMapMerge
      "the index maps of two occurrences of a variable merged, entries of dimensions
       after keep are whole in a block and also match a fixed index"
      input list<LoopDimMap> m1;
      input list<LoopDimMap> m2;
      input Integer keep;
      output Boolean ok = listLength(m1) == listLength(m2);
      output list<LoopDimMap> m = {};
    protected
      LoopDimMap e1, e2;
    algorithm
      if not ok then return; end if;
      for tpl in List.zip(m1, m2) loop
        (e1, e2) := tpl;
        if sparsityLoopMapEqual({e1}, {e2}) or (Util.tuple21(e1) > keep and (Util.tuple21(e2) == 0 or Util.tuple21(e2) > keep)) then
          m := e1 :: m;
        elseif Util.tuple21(e2) > keep and Util.tuple21(e1) == 0 then
          m := e2 :: m;
        else
          ok := false;
          return;
        end if;
      end for;
      m := listReverse(m);
    end sparsityLoopMapMerge;

    function sparsityLoopMapEqual
      input list<LoopDimMap> m1;
      input list<LoopDimMap> m2;
      output Boolean b = listLength(m1) == listLength(m2);
    algorithm
      if b then
        for tpl in List.zip(m1, m2) loop
          if Util.tuple21(Util.tuple21(tpl)) <> Util.tuple21(Util.tuple22(tpl))
             or not Expression.isEqual(Util.tuple22(Util.tuple21(tpl)), Util.tuple22(Util.tuple22(tpl))) then
            b := false;
            return;
          end if;
        end for;
      end if;
    end sparsityLoopMapEqual;

    function sparsityLoopToBlock
      "a cref of an equation in the frame of the block: j_p -> i_k + c (or c)"
      input ComponentRef cref;
      input list<ComponentRef> frame;
      input LoopMap d;
      input list<ComponentRef> block_iters;
      input Integer keep "subscripts with the block iterators after it are whole";
      output ComponentRef res;
    protected
      UnorderedMap<ComponentRef, Expression> bindings = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    algorithm
      for tpl in List.zip(frame, d) loop
        UnorderedMap.add(Util.tuple21(tpl), if Util.tuple21(Util.tuple22(tpl)) > 0
          then sparsitySimplify(Expression.MULTARY({Expression.fromCref(listGet(block_iters, Util.tuple21(Util.tuple22(tpl)))), Util.tuple22(Util.tuple22(tpl))}, {},
            Operator.makeAdd(Type.INTEGER())))
          else Util.tuple22(Util.tuple22(tpl)), bindings);
      end for;
      res := ComponentRef.mapExp(ComponentRef.mapExp(cref, function sparsityBind(bindings = bindings)), sparsitySimplify);
      if keep < listLength(block_iters) then
        res := ComponentRef.mapSubscripts(res, function sparsityWholeIfContains(iters = List.stripN(block_iters, keep)), true);
      end if;
    end sparsityLoopToBlock;

    function sparsityWholeIfContains
      "the whole dimension if the subscript contains one of the iterators"
      input output Subscript sub;
      input list<ComponentRef> iters;
    algorithm
      if not Subscript.isWhole(sub) and List.any(iters, function Expression.containsCref(exp = Subscript.toExp(sub))) then
        sub := Subscript.WHOLE();
      end if;
    end sparsityWholeIfContains;

    function sparsityLoopResolve
      "the dependencies of a cref that is no loop variable, like for the other equations"
      input ComponentRef cref;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_map;
      input Templates template_map;
      input UnorderedMap<ComponentRef, SliceAliases> slice_map;
      input Iterator iter "the iterator of the equation using cref";
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_keys;
      output list<ComponentRef> deps = {cref};
    protected
      list<ComponentRef> alias_deps, template_deps, uncovered;
      list<ConditionalDeps> conditionals;
      Boolean handled;
      Option<list<ComponentRef>> opt;
    algorithm
      if sparsityInSet(cref, seed_set) or UnorderedSet.contains(cref, seed_set) then
        return;
      end if;
      opt := UnorderedMap.get(cref, inner_map);
      if isSome(opt) then
        deps := Util.getOption(opt);
        return;
      end if;
      alias_deps := sparsitySliceAliasDeps(cref, slice_map);
      if not listEmpty(alias_deps) then
        deps := alias_deps;
        return;
      end if;
      (handled, template_deps, conditionals, uncovered) := sparsityTemplateDeps(cref, template_map, iter, inner_map, inner_keys);
      if handled then
        deps := listAppend(listAppend(template_deps, uncovered), List.flatten(list(Util.tuple22(c) for c in conditionals)));
        return;
      end if;
      opt := UnorderedMap.get(ComponentRef.stripSubscriptsAll(cref), inner_map);
      if isSome(opt) then
        // dependencies of another equation, their iterators are expanded by the caller
        deps := Util.getOption(opt);
      end if;
    end sparsityLoopResolve;

    type InnerTemplate = tuple<ComponentRef, list<ComponentRef>, Iterator> "solved cref with the subscripts of its equation, its dependencies, the iterator of the equation";
    type InnerTemplates = list<InnerTemplate>;
    type IndexedTemplates = UnorderedMap<String, InnerTemplates> "by the index key of the solved crefs";

    uniontype Templates
      "The templates of the solved crefs, by variable. Literal subscripts in dimensions that are
      not resizable tell elements apart (see sparsityUnify), the templates are also indexed by them."
      record TEMPLATES
        UnorderedMap<ComponentRef, InnerTemplates> all "by variable, newest first";
        UnorderedMap<ComponentRef, IndexedTemplates> indexed "by variable and the literals of the dimensions that are not resizable";
        UnorderedMap<ComponentRef, InnerTemplates> other "the templates without such literals, by variable";
      end TEMPLATES;
    end Templates;

    function sparsityTemplatesNew
      output Templates templates = TEMPLATES(
        UnorderedMap.new<InnerTemplates>(ComponentRef.hash, ComponentRef.isEqual),
        UnorderedMap.new<IndexedTemplates>(ComponentRef.hash, ComponentRef.isEqual),
        UnorderedMap.new<InnerTemplates>(ComponentRef.hash, ComponentRef.isEqual));
    end sparsityTemplatesNew;

    function sparsityTemplatesGet
      "all templates of a variable"
      input ComponentRef stripped;
      input Templates templates;
      output InnerTemplates result = UnorderedMap.getOrDefault(stripped, templates.all, {});
    end sparsityTemplatesGet;

    function sparsityTemplatesAdd
      input InnerTemplate template;
      input Templates templates;
    protected
      ComponentRef stripped = ComponentRef.stripSubscriptsAll(Util.tuple31(template));
    algorithm
      UnorderedMap.add(stripped, template :: sparsityTemplatesGet(stripped, templates), templates.all);
      sparsityTemplatesAddIndexed(template, stripped, templates);
    end sparsityTemplatesAdd;

    function sparsityTemplatesSet
      "replaces the templates of a variable"
      input ComponentRef stripped;
      input InnerTemplates new_templates;
      input Templates templates;
    algorithm
      UnorderedMap.add(stripped, UnorderedMap.new<InnerTemplates>(stringHashDjb2, stringEq), templates.indexed);
      UnorderedMap.add(stripped, {}, templates.other);
      UnorderedMap.add(stripped, new_templates, templates.all);
      for t in listReverse(new_templates) loop
        sparsityTemplatesAddIndexed(t, stripped, templates);
      end for;
    end sparsityTemplatesSet;

    function sparsityTemplateCandidates
      "the templates that can match a cref, all of its variable if it has no index key"
      input ComponentRef cref;
      input ComponentRef stripped;
      input Templates templates;
      output InnerTemplates result;
    algorithm
      result := match sparsityTemplateIndexKey(cref, stripped)
        local
          String key;
        case SOME(key) then listAppend(match UnorderedMap.get(stripped, templates.indexed)
            local
              IndexedTemplates by_key;
            case SOME(by_key) then UnorderedMap.getOrDefault(key, by_key, {});
            else {};
          end match, UnorderedMap.getOrDefault(stripped, templates.other, {}));
        else sparsityTemplatesGet(stripped, templates);
      end match;
    end sparsityTemplateCandidates;

    function sparsityTemplatesAddIndexed
      input InnerTemplate template;
      input ComponentRef stripped;
      input Templates templates;
    algorithm
      () := match sparsityTemplateIndexKey(Util.tuple31(template), stripped)
        local
          String key;
          IndexedTemplates by_key;
          list<String> keys;
        case SOME(key) algorithm
          if not UnorderedMap.contains(stripped, templates.indexed) then
            UnorderedMap.add(stripped, UnorderedMap.new<InnerTemplates>(stringHashDjb2, stringEq), templates.indexed);
          end if;
          by_key := UnorderedMap.getSafe(stripped, templates.indexed, sourceInfo());
          UnorderedMap.add(key, template :: UnorderedMap.getOrDefault(key, by_key, {}), by_key);
        then ();
        else algorithm
          keys := sparsityTemplateRangeKeys(template, stripped);
          if listEmpty(keys) then
            UnorderedMap.add(stripped, template :: UnorderedMap.getOrDefault(stripped, templates.other, {}), templates.other);
          else
            if not UnorderedMap.contains(stripped, templates.indexed) then
              UnorderedMap.add(stripped, UnorderedMap.new<InnerTemplates>(stringHashDjb2, stringEq), templates.indexed);
            end if;
            by_key := UnorderedMap.getSafe(stripped, templates.indexed, sourceInfo());
            for k in keys loop
              UnorderedMap.add(k, template :: UnorderedMap.getOrDefault(k, by_key, {}), by_key);
            end for;
          end if;
        then ();
      end match;
    end sparsityTemplatesAddIndexed;

    function sparsityTemplateRangeKeys
      "the index keys of the elements a template x[i] with i in a:b solves, {} if the range is
      long or no literal. Long ranges are not split, they are few and their keys would be many."
      input InnerTemplate template;
      input ComponentRef stripped;
      output list<String> keys = {};
    protected
      constant Integer MAX_RANGE = 64;
      list<Subscript> subs = ComponentRef.subscriptsAllWithWholeFlat(Util.tuple31(template));
      list<Boolean> resizable = sparsityResizableDims(stripped);
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
      list<Option<String>> values = {} "NONE() for the iterator";
      Option<tuple<Integer, Integer>> bounds = NONE();
      Boolean res;
      Integer v, k, first, last;
      ComponentRef iter;
      String prefix;
    algorithm
      (names, ranges, maps) := Iterator.getFrames(Util.tuple33(template));
      for sub in subs loop
        (res, resizable) := match resizable
          local
            Boolean r;
            list<Boolean> rest;
          case r :: rest then (r, rest);
          else (false, {});
        end match;
        if not res then
          () := match sub
            case Subscript.INDEX(index = Expression.INTEGER(value = v)) algorithm
              values := SOME(intString(v)) :: values;
            then ();
            case Subscript.INDEX(index = Expression.CREF(cref = iter)) guard(isNone(bounds)) algorithm
              k := List.positionOnTrue(names, function ComponentRef.isEqual(cref2 = iter));
              if k < 1 or isSome(listGet(maps, k)) then
                return;
              end if;
              bounds := sparsityShortRange(listGet(ranges, k), MAX_RANGE);
              if isNone(bounds) then
                return;
              end if;
              values := NONE() :: values;
            then ();
            else algorithm
              return;
            then ();
          end match;
        end if;
      end for;
      if isNone(bounds) then
        return;
      end if;
      SOME((first, last)) := bounds;
      prefix := intString(listLength(subs)) + "/";
      v := last;
      while v >= first loop
        keys := prefix + stringDelimitList(list(sparsityRangeKeyValue(o, v) for o in values), ",") :: keys;
        v := v - 1;
      end while;
    end sparsityTemplateRangeKeys;

    function sparsityShortRange
      "the bounds of a range a:b with literal bounds and at most max_size elements"
      input Expression range;
      input Integer max_size;
      output Option<tuple<Integer, Integer>> bounds;
    algorithm
      bounds := match range
        local
          Integer a, b;
        case Expression.RANGE(start = Expression.INTEGER(value = a), stop = Expression.INTEGER(value = b))
          guard(sparsityUnitStep(range) and b >= a and b - a < max_size) then SOME((a, b));
        else NONE();
      end match;
    end sparsityShortRange;

    function sparsityRangeKeyValue
      input Option<String> literal;
      input Integer value "of the iterator";
      output String str;
    algorithm
      str := match literal
        local
          String s;
        case SOME(s) then s;
        else intString(value);
      end match;
    end sparsityRangeKeyValue;

    function sparsityTemplateIndexKey
      "the number of subscripts and the literals of the dimensions that are not resizable,
      NONE() if one of these is no literal"
      input ComponentRef cref;
      input ComponentRef stripped;
      output Option<String> key = NONE();
    protected
      list<Subscript> subs = ComponentRef.subscriptsAllWithWholeFlat(cref);
      list<Boolean> resizable = sparsityResizableDims(stripped);
      list<String> values = {};
      Boolean res;
      Integer v;
    algorithm
      for sub in subs loop
        (res, resizable) := match resizable
          local
            Boolean r;
            list<Boolean> rest;
          case r :: rest then (r, rest);
          else (false, {});
        end match;
        if not res then
          () := match sub
            case Subscript.INDEX(index = Expression.INTEGER(value = v)) algorithm
              values := intString(v) :: values;
            then ();
            else algorithm
              return;
            then ();
          end match;
        end if;
      end for;
      key := SOME(intString(listLength(subs)) + "/" + stringDelimitList(values, ","));
    end sparsityTemplateIndexKey;

    type Condition = tuple<ComponentRef, Expression> "an iterator and the range it is restricted to";
    type ConditionalDeps = tuple<list<Condition>, list<ComponentRef>> "dependencies of some iterations only";
    type LocalDep = tuple<list<ComponentRef>, Dependency, Boolean> "resolved dependencies of a dependency of an equation, repeated";
    type LoopMembers = list<tuple<Iterator, ComponentRef>> "the elements of an algebraic loop, by an iterator and a cref with its iterators";
    type Positions = UnorderedSet<Integer> "flat positions (zero based) of the elements of a loop variable";
    type CachedPositions = list<tuple<Iterator, list<Integer>>> "the element positions of a cref, by iterator";
    type PositionCache = UnorderedMap<ComponentRef, CachedPositions>;
    type VirtualDep = enumeration(NO "no virtual variable", ONLY "elements of a loop", BOTH "elements of a loop and others");
    type ConditionGroup = tuple<list<Condition>, list<LocalDep>>;

    function sparsityGroupConditions
      "the dependencies with equal conditions, the groups in the order of their first dependency"
      input list<tuple<list<Condition>, LocalDep>> cond_deps;
      output list<ConditionGroup> groups;
    protected
      type LocalDeps = list<LocalDep>;
      UnorderedMap<list<Condition>, LocalDeps> map = UnorderedMap.new<LocalDeps>(sparsityConditionsHash, sparsityConditionsEqual);
      list<Condition> conditions;
      LocalDep local_dep;
    algorithm
      for c in cond_deps loop
        (conditions, local_dep) := c;
        UnorderedMap.add(conditions, local_dep :: UnorderedMap.getOrDefault(conditions, map, {}), map);
      end for;
      groups := UnorderedMap.toList(map);
    end sparsityGroupConditions;

    function sparsityConditionsHash
      input list<Condition> conditions;
      output Integer hash = Util.HASH_SEED;
    algorithm
      for c in conditions loop
        hash := Expression.hashContinue(Util.tuple22(c), ComponentRef.hashContinue(Util.tuple21(c), false, hash));
      end for;
    end sparsityConditionsHash;

    function sparsityConditionsEqual
      input list<Condition> c1;
      input list<Condition> c2;
      output Boolean b = listLength(c1) == listLength(c2);
    algorithm
      if b then
        for tpl in List.zip(c1, c2) loop
          if not (ComponentRef.isEqual(Util.tuple21(Util.tuple21(tpl)), Util.tuple21(Util.tuple22(tpl)))
              and Expression.isEqual(Util.tuple22(Util.tuple21(tpl)), Util.tuple22(Util.tuple22(tpl)))) then
            b := false;
            return;
          end if;
        end for;
      end if;
    end sparsityConditionsEqual;
    type UnifyStatus = enumeration(DIFFERENT, MATCHED, UNKNOWN) "the subscripts address different elements, match with bindings or can not be compared";

    function sparsityAddTemplate
      input ComponentRef cref;
      input list<ComponentRef> deps;
      input Templates template_map;
      input Iterator iter = Iterator.EMPTY() "the iterations the template holds for, empty for all";
    algorithm
      sparsityTemplatesAdd((cref, deps, iter), template_map);
    end sparsityAddTemplate;

    function sparsityTemplateDeps
      "x[e] from the inner equations solving x[f(i)] with dependencies y[g(i)]: y[g(f^-1(e))].
      Not handled if a subscript can not be matched this way. Templates that only match
      for some values of the iterators of e (x[1] or the range of i) give conditional dependencies."
      input ComponentRef cref;
      input Templates template_map;
      input Iterator iter "the iterator of the equation using cref";
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_map;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_keys;
      output Boolean handled = false;
      output list<ComponentRef> deps = {};
      output list<ConditionalDeps> conditionals = {};
      output list<ComponentRef> uncovered = {} "dependencies of the solved crefs without templates, for the iterations no template holds for";
    protected
      Iterator key_iter;
      list<Condition> conditions;
      list<Expression> guards;
      list<ComponentRef> tpl_deps;
      ComponentRef stripped = ComponentRef.stripSubscriptsAll(cref);
      InnerTemplates original = sparsityTemplatesGet(stripped, template_map);
      InnerTemplates templates;
      list<Subscript> subs = ComponentRef.subscriptsAllWithWholeFlat(cref);
      UnifyStatus status;
      UnorderedMap<ComponentRef, Expression> bindings;
      ComponentRef key, dep;
      list<ComponentRef> key_deps;
      Boolean matched = false, unconditional = false;
      UnorderedSet<ComponentRef> template_keys;
      // literals in resizable dimensions can be positions at the analysis sizes (x[4] for x[N + 1])
      list<Boolean> exact_literals = list(not b for b in sparsityResizableDims(stripped));
    algorithm
      // a literal key binds nothing, an iterator would match all of them
      if List.hasSeveralElements(original) and sparsityCrefHasIterator(cref) then
        templates := sparsityGeneralizeTemplates(original, stripped);
        if not referenceEq(templates, original) then
          sparsityTemplatesSet(stripped, templates, template_map);
        end if;
      end if;
      templates := sparsityTemplateCandidates(cref, stripped, template_map);
      for template in templates loop
        (key, key_deps, key_iter) := template;
        (status, bindings, conditions, guards) := sparsityUnify(ComponentRef.subscriptsAllWithWholeFlat(key), subs, key_iter, exact_literals);
        if status == UnifyStatus.UNKNOWN then
          return;
        elseif status == UnifyStatus.MATCHED then
          matched := true;
          tpl_deps := {};
          for d in key_deps loop
            // an iterator of the inner equation that does not occur in the solved cref addresses all
            // elements, only of the last dimension if the others are bound (the shape codegen supports)
            dep := sparsityWholeLastIfUnbound(d, bindings);
            if sparsityHasUnbound(dep, bindings) then
              tpl_deps := ComponentRef.stripSubscriptsAll(d) :: tpl_deps;
            else
              dep := ComponentRef.mapExp(ComponentRef.mapExp(dep, function sparsityBind(bindings = bindings)), sparsitySimplify);
              dep := sparsityGuard(dep, guards);
              dep := sparsityResolveLookups(dep);
              if sparsityInBounds(dep) then
                tpl_deps := dep :: tpl_deps;
              end if;
            end if;
          end for;
          if listEmpty(conditions) then
            unconditional := true;
            deps := listAppend(tpl_deps, deps);
          else
            conditionals := (conditions, tpl_deps) :: conditionals;
          end if;
        end if;
      end for;
      handled := matched;
      // the iterations no template holds for are solved by components without templates, or not at all
      if matched and not unconditional and not sparsityConditionsCover(conditionals, iter) then
        template_keys := UnorderedSet.fromList(list(Util.tuple31(t) for t in original), ComponentRef.hash, ComponentRef.isEqual);
        for key in UnorderedMap.getOrDefault(stripped, inner_keys, {}) loop
          if not UnorderedSet.contains(key, template_keys) then
            uncovered := listAppend(UnorderedMap.getOrDefault(key, inner_map, {}), uncovered);
          end if;
        end for;
        uncovered := UnorderedSet.unique_list(uncovered, ComponentRef.hash, ComponentRef.isEqual);
      end if;
    end sparsityTemplateDeps;

    function sparsityConditionsCover
      "true if the conditions of the dependencies together hold for all iterations"
      input list<ConditionalDeps> conditionals;
      input Iterator iter;
      output Boolean covered;
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
    algorithm
      (names, ranges, _) := Iterator.getFrames(iter);
      covered := sparsityBoxesCover(List.zip(names, ranges), list(Util.tuple21(c) for c in conditionals));
    end sparsityConditionsCover;

    function sparsityBoxesCover
      "true if the boxes (conditions on frames) cover all frames. Sweeps the first frame in
      segments in which the same boxes hold, the boxes of a segment have to cover the other frames."
      input list<tuple<ComponentRef, Expression>> frames;
      input list<list<Condition>> boxes;
      output Boolean covered = false;
    protected
      ComponentRef name;
      Expression range, cur, stop, seg_stop, box_start;
      list<list<Condition>> segment_boxes;
      list<Condition> rest;
      Option<tuple<Expression, Expression>> interval;
      Boolean ok;
    algorithm
      // conditions that hold for the whole frame do not restrict
      boxes := list(list(c for c guard(not sparsityHoldsForFrame(c, frames)) in box) for box in boxes);
      if List.any(boxes, listEmpty) then
        covered := true;
        return;
      end if;
      if listEmpty(frames) or listEmpty(boxes) then
        return;
      end if;
      (name, range) :: _ := frames;
      () := match range
        case Expression.RANGE(start = cur, stop = stop) guard(sparsityUnitStep(range)) then ();
        else algorithm return; then ();
      end match;
      if Expression.isInteger(cur) and Expression.isInteger(stop) then
        (covered, ok) := sparsityBoxesCoverInteger(frames, boxes, name, Expression.integerValue(cur), Expression.integerValue(stop));
        if ok then
          return;
        end if;
      end if;
      while true loop
        segment_boxes := {};
        seg_stop := stop;
        for box in boxes loop
          (interval, rest, ok) := sparsityBoxInterval(box, name);
          if not ok then
            return;
          end if;
          if isNone(interval) then
            segment_boxes := rest :: segment_boxes;
          else
            SOME((box_start, range)) := interval;
            if sparsityStartsAtOrBefore(box_start, cur) and sparsityStartsAtOrBefore(cur, range) then
              // the box holds from cur on, the segment ends at its stop at the latest
              segment_boxes := rest :: segment_boxes;
              if sparsityStartsAtOrBefore(range, seg_stop) then
                seg_stop := range;
              elseif not sparsityStartsAtOrBefore(seg_stop, range) then
                return;
              end if;
            elseif not sparsityStartsAtOrBefore(box_start, cur) then
              // the box starts later, the segment ends before it
              box_start := sparsityPlus(box_start, -1);
              if sparsityStartsAtOrBefore(box_start, seg_stop) then
                if sparsityStartsAtOrBefore(cur, box_start) then
                  seg_stop := box_start;
                end if;
              elseif not sparsityStartsAtOrBefore(seg_stop, box_start) then
                return;
              end if;
            end if;
          end if;
        end for;
        if listEmpty(segment_boxes) or not sparsityBoxesCover(listRest(frames), segment_boxes) then
          return;
        end if;
        if sparsityStartsAtOrBefore(stop, seg_stop) then
          covered := true;
          return;
        end if;
        cur := sparsityPlus(seg_stop, 1);
      end while;
    end sparsityBoxesCover;

    function sparsityHoldsForFrame
      input Condition c;
      input list<tuple<ComponentRef, Expression>> frames;
      output Boolean b = false;
    algorithm
      for f in frames loop
        if ComponentRef.isEqual(Util.tuple21(c), Util.tuple21(f)) then
          b := Expression.isEqual(Util.tuple22(c), Util.tuple22(f));
          return;
        end if;
      end for;
    end sparsityHoldsForFrame;

    function sparsityBoxesCoverInteger
      "sparsityBoxesCover for a first frame and boxes with integer bounds. Sweeps the boxes
      sorted by their starts, the segments end where a box starts or ends."
      input list<tuple<ComponentRef, Expression>> frames;
      input list<list<Condition>> boxes;
      input ComponentRef name;
      input Integer first;
      input Integer last;
      output Boolean covered = false;
      output Boolean handled = true "false if a bound is no integer";
    protected
      type Box = tuple<Integer, Integer, list<Condition>>;
      list<Box> intervals = {};
      array<Box> sorted;
      list<list<Condition>> always = {};
      list<tuple<Integer, list<Condition>>> active = {} "the stops and other conditions of the boxes that hold at cur";
      Option<tuple<Expression, Expression>> interval;
      list<Condition> rest;
      Boolean ok;
      Expression start, stop;
      Integer cur = first, seg_stop, k = 1, lo, hi;
    algorithm
      for box in boxes loop
        (interval, rest, ok) := sparsityBoxInterval(box, name);
        if not ok then
          return;
        end if;
        if isNone(interval) then
          always := rest :: always;
        else
          SOME((start, stop)) := interval;
          if not (Expression.isInteger(start) and Expression.isInteger(stop)) then
            handled := false;
            return;
          end if;
          lo := max(Expression.integerValue(start), first);
          hi := min(Expression.integerValue(stop), last);
          if lo <= hi then
            intervals := (lo, hi, rest) :: intervals;
          end if;
        end if;
      end for;
      sorted := listArray(List.sort(intervals, sparsityBoxStartGreater));
      while true loop
        while k <= arrayLength(sorted) and Util.tuple31(sorted[k]) <= cur loop
          active := (Util.tuple32(sorted[k]), Util.tuple33(sorted[k])) :: active;
          k := k + 1;
        end while;
        active := list(a for a guard(Util.tuple21(a) >= cur) in active);
        if listEmpty(active) and listEmpty(always) then
          return;
        end if;
        seg_stop := last;
        for a in active loop
          seg_stop := min(seg_stop, Util.tuple21(a));
        end for;
        if k <= arrayLength(sorted) then
          seg_stop := min(seg_stop, Util.tuple31(sorted[k]) - 1);
        end if;
        if not sparsityBoxesCover(listRest(frames), List.append_reverse(list(Util.tuple22(a) for a in active), always)) then
          return;
        end if;
        if seg_stop >= last then
          covered := true;
          return;
        end if;
        cur := seg_stop + 1;
      end while;
    end sparsityBoxesCoverInteger;

    function sparsityBoxStartGreater
      input tuple<Integer, Integer, list<Condition>> a;
      input tuple<Integer, Integer, list<Condition>> b;
      output Boolean greater = Util.tuple31(a) > Util.tuple31(b);
    end sparsityBoxStartGreater;

    function sparsityBoxInterval
      "the interval of a box on a frame, NONE() if it does not restrict it, and its other conditions"
      input list<Condition> box;
      input ComponentRef name;
      output Option<tuple<Expression, Expression>> interval = NONE();
      output list<Condition> rest = {};
      output Boolean ok = true;
    algorithm
      for c in box loop
        if ComponentRef.isEqual(Util.tuple21(c), name) then
          () := match Util.tuple22(c)
            local
              Expression start, stop;
            case Expression.RANGE(start = start, stop = stop) guard(isNone(interval) and sparsityUnitStep(Util.tuple22(c))) algorithm
              interval := SOME((start, stop));
            then ();
            else algorithm
              ok := false;
            then ();
          end match;
        else
          rest := c :: rest;
        end if;
      end for;
    end sparsityBoxInterval;

    function sparsityLiteralBefore
      "a < b by a constant"
      input Expression a;
      input Expression b;
      output Boolean res;
    protected
      Expression d = sparsityDifference(a, b);
    algorithm
      res := Expression.isInteger(d) and Expression.integerValue(d) < 0;
    end sparsityLiteralBefore;

    function sparsityStartsAtOrBefore
      "a <= b, for large values of the parameters (like the boxes of resizable for-equations)"
      input Expression a;
      input Expression b;
      output Boolean res;
    protected
      Expression d = sparsityDifference(a, b);
    algorithm
      if not Expression.isInteger(d) then
        d := sparsitySimplify(Expression.map(d, sparsityLargeParameter));
      end if;
      res := Expression.isEqual(a, b) or Expression.isInteger(d) and Expression.integerValue(d) <= 0;
    end sparsityStartsAtOrBefore;

    function sparsityLargeParameter
      input output Expression exp;
    algorithm
      exp := match exp
        case Expression.CREF() guard(not ComponentRef.isIterator(exp.cref)) then Expression.INTEGER(1048576);
        else exp;
      end match;
    end sparsityLargeParameter;

    function sparsityGeneralizeTemplates
      "the templates x[k] -> {y[k + c], ...} of all elements of x as one template x[$tpl] -> {y[$tpl + c], ...}.
      The few elements with other dependencies (e.g. at the boundaries) keep their templates."
      input output InnerTemplates templates;
      input ComponentRef stripped;
    protected
      ComponentRef iter = ComponentRef.makeIterator(InstNode.newIterator("$tpl", Type.INTEGER(), sourceInfo()), Type.INTEGER());
      UnorderedSet<Integer> values = UnorderedSet.new(Util.id, intEq);
      list<tuple<InnerTemplate, Integer, UnorderedSet<ComponentRef>>> normalized = {};
      tuple<InnerTemplate, Integer, UnorderedSet<ComponentRef>> pattern;
      InnerTemplates exceptions;
      Integer value, size;
    algorithm
      try
        size := ComponentRef.size(stripped, false);
      else
        return;
      end try;
      if size < 3 or listLength(templates) <> size then
        return;
      end if;
      for template in templates loop
        value := match ComponentRef.subscriptsAllWithWholeFlat(Util.tuple31(template))
          case {Subscript.INDEX(index = Expression.INTEGER(value))} then value;
          else -1;
        end match;
        if value < 0 or UnorderedSet.contains(value, values) then
          return;
        end if;
        UnorderedSet.add(value, values);
        normalized := (template, value, UnorderedSet.fromList(list(ComponentRef.mapSubscripts(d, function sparsityOffsetSubscript(iter = iter, value = value), true)
          for d in Util.tuple32(template)), ComponentRef.hash, ComponentRef.isEqual)) :: normalized;
      end for;
      // the boundaries are more likely to differ than the middle
      pattern := listGet(normalized, intDiv(size, 2) + 1);
      exceptions := list(Util.tuple31(t) for t guard(not UnorderedSet.isEqual(Util.tuple33(t), Util.tuple33(pattern))) in normalized);
      if listLength(exceptions) > max(2, intDiv(size, 10)) then
        return;
      end if;
      templates := (ComponentRef.mapSubscripts(Util.tuple31(Util.tuple31(pattern)), function sparsityOffsetSubscript(iter = iter, value = Util.tuple32(pattern)), true),
        UnorderedSet.toList(Util.tuple33(pattern)), Iterator.EMPTY()) :: exceptions;
    end sparsityGeneralizeTemplates;

    function sparsityOffsetSubscript
      "x[w] as x[iter + w - value]"
      input output Subscript sub;
      input ComponentRef iter;
      input Integer value;
    protected
      Integer w;
    algorithm
      sub := match sub
        case Subscript.INDEX(index = Expression.INTEGER(value = w)) then Subscript.INDEX(if w == value then Expression.fromCref(iter)
          else Expression.BINARY(Expression.fromCref(iter), Operator.makeAdd(Type.INTEGER()), Expression.INTEGER(w - value)));
        else sub;
      end match;
    end sparsityOffsetSubscript;

    function sparsityResizableDims
      "for each dimension of all parts of a cref without subscripts, outermost first"
      input ComponentRef cref;
      output list<Boolean> resizable = {};
    algorithm
      for part in ComponentRef.toListReverse(cref) loop
        resizable := listAppend(resizable, list(Dimension.isResizable(d) for d in Type.arrayDims(ComponentRef.nodeType(part))));
      end for;
    end sparsityResizableDims;

    function sparsityUnify
      input list<Subscript> key_subs;
      input list<Subscript> subs;
      input Iterator key_iter "the ranges of the key iterators";
      input list<Boolean> exact_literals "for each subscript, false: literal keys match all elements";
      output UnifyStatus status = UnifyStatus.MATCHED;
      output UnorderedMap<ComponentRef, Expression> bindings = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
      output list<Condition> conditions = {} "ranges of the iterators of subs for which they match";
      output list<Expression> guards = {} "conditions that are no iterator ranges, e.g. lookups {3, 2, 5}[i] == 5";
    protected
      Expression key_exp, exp, value, offset;
      Boolean ok, negated;
      ComponentRef iter;
      Boolean has_iter = List.any(key_subs, sparsitySubHasIterator);
      list<Boolean> exact = exact_literals;
      Boolean exact_literal;
    algorithm
      if listLength(key_subs) <> listLength(subs) then
        status := UnifyStatus.UNKNOWN;
        return;
      end if;
      for tpl in List.zip(key_subs, subs) loop
        exact := if listEmpty(exact) then {true} else exact;
        exact_literal :: exact := exact;
        () := match tpl
          case (Subscript.WHOLE(), _) then ();
          // a constant slice next to iterators (y[$i1, 1:3]), without iterators the key binds nothing
          case (Subscript.SLICE(slice = key_exp), _) guard(has_iter and not sparsityHasIterator(key_exp)) algorithm
            () := match Util.tuple22(tpl)
              case Subscript.INDEX(index = exp) guard(not sparsitySliceContains(key_exp, exp)) algorithm
                status := UnifyStatus.DIFFERENT;
              then ();
              else ();
            end match;
          then ();
          // a literal or a parameter (x[N]) binds nothing, it can only be told apart from another literal
          // or restricts an iterator (x[i + 1] only matches x[3] for i = 2)
          case (Subscript.INDEX(index = key_exp), _) guard(not exact_literal and Expression.isInteger(key_exp)) then ();
          case (Subscript.INDEX(index = key_exp), _) guard(not sparsityHasIterator(key_exp)) algorithm
            () := match Util.tuple22(tpl)
              case Subscript.INDEX(index = exp) guard(Expression.isInteger(exp) and Expression.isInteger(key_exp)) algorithm
                if Expression.integerValue(exp) <> Expression.integerValue(key_exp) then
                  status := UnifyStatus.DIFFERENT;
                end if;
              then ();
              case Subscript.INDEX(index = exp) algorithm
                (conditions, guards) := sparsityCondition(exp, key_exp, key_exp, conditions, guards);
              then ();
              else ();
            end match;
          then ();
          // a symbolic index without iterators (e.g. x[N] of a resizable array) may match, like a literal
          case (Subscript.INDEX(index = key_exp), _) guard(not Expression.contains(key_exp, Expression.isIterator)) then ();
          // several elements (x[i, :]) leave the iterator unbound, dependencies using it become whole arrays
          case (Subscript.INDEX(), Subscript.WHOLE()) then ();
          case (Subscript.INDEX(), Subscript.SLICE()) then ();
          case (Subscript.INDEX(index = key_exp), Subscript.INDEX(index = exp)) algorithm
            (ok, iter, offset, negated) := sparsityIteratorOffset(key_exp);
            if ok then
              value := if negated
                then SimplifyExp.simplify(Expression.BINARY(offset, Operator.makeSub(Type.INTEGER()), exp))
                else SimplifyExp.simplify(Expression.BINARY(exp, Operator.makeSub(Type.INTEGER()), offset));
              if UnorderedMap.contains(iter, bindings) and not Expression.isEqual(value, UnorderedMap.getSafe(iter, bindings, sourceInfo())) then
                status := UnifyStatus.UNKNOWN;
              else
                UnorderedMap.add(iter, value, bindings);
                (status, conditions, guards) := sparsityKeyRange(iter, value, key_iter, conditions, guards);
              end if;
            else
              status := UnifyStatus.UNKNOWN;
            end if;
          then ();
          else algorithm
            status := UnifyStatus.UNKNOWN;
          then ();
        end match;
        if status <> UnifyStatus.MATCHED then
          return;
        end if;
      end for;
    end sparsityUnify;

    function sparsitySliceContains
      "false if a literal index is not an element of a slice with literal bounds, or a
      symbolic index is beyond a bound of a range by a constant (N + 1 for 1:N)"
      input Expression slice;
      input Expression index;
      output Boolean b = true;
    protected
      Integer v, start, step, stop;
    algorithm
      if not Expression.isInteger(index) then
        b := match slice
          case Expression.RANGE() guard(isNone(slice.step) or Expression.isOne(Util.getOption(slice.step)))
            then not (sparsityLiteralBefore(index, slice.start) or sparsityLiteralBefore(slice.stop, index));
          else true;
        end match;
        return;
      end if;
      v := Expression.integerValue(index);
      b := match slice
        case Expression.RANGE(start = Expression.INTEGER(start), step = NONE(), stop = Expression.INTEGER(stop))
          then v >= start and v <= stop;
        // only one bound is known, e.g. 1:N
        case Expression.RANGE(start = Expression.INTEGER(start), step = NONE()) then v >= start;
        case Expression.RANGE(step = NONE(), stop = Expression.INTEGER(stop)) then v <= stop;
        case Expression.RANGE(start = Expression.INTEGER(start), step = SOME(Expression.INTEGER(step)), stop = Expression.INTEGER(stop))
          guard(step <> 0)
          then (step > 0 and v >= start and v <= stop or step < 0 and v <= start and v >= stop) and intMod(v - start, step) == 0;
        case Expression.ARRAY() guard(Array.all(slice.elements, Expression.isInteger))
          then Array.any(slice.elements, function Expression.isEqual(exp2 = index));
        else true;
      end match;
    end sparsitySliceContains;

    function sparsityKeyRange
      "the value of a key iterator has to be in its range"
      input ComponentRef iter;
      input Expression value;
      input Iterator key_iter;
      output UnifyStatus status = UnifyStatus.MATCHED;
      input output list<Condition> conditions;
      input output list<Expression> guards;
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
      Integer k;
      Expression start, stop;
    algorithm
      (names, ranges, maps) := Iterator.getFrames(key_iter);
      k := List.positionOnTrue(names, function ComponentRef.isEqual(cref2 = iter));
      if k < 1 or isSome(listGet(maps, k)) then
        return;
      end if;
      () := match listGet(ranges, k)
        case Expression.RANGE(start = start, stop = stop) guard(sparsityUnitStep(listGet(ranges, k))) algorithm
          if Expression.isInteger(value) then
            if not sparsitySliceContains(listGet(ranges, k), value) then
              status := UnifyStatus.DIFFERENT;
            end if;
          else
            (conditions, guards) := sparsityCondition(value, start, stop, conditions, guards);
          end if;
        then ();
        else ();
      end match;
    end sparsityKeyRange;

    function sparsityCondition
      "i + o in start:stop -> i in start - o:stop - o, any other expression gives the guard
      start <= exp and exp <= stop"
      input Expression exp;
      input Expression start;
      input Expression stop;
      input output list<Condition> conditions;
      input output list<Expression> guards;
    protected
      Boolean ok, negated;
      ComponentRef iter;
      Expression offset;
    algorithm
      (ok, iter, offset, negated) := sparsityIteratorOffset(exp);
      if ok and not negated then
        conditions := (iter, Expression.makeRange(
          sparsityDifference(start, offset), NONE(), sparsityDifference(stop, offset))) :: conditions;
      elseif sparsityHasIterator(exp) then
        guards := (if Expression.isEqual(start, stop)
          then Expression.RELATION(exp, Operator.makeEqual(Type.INTEGER()), start, -1)
          else Expression.LBINARY(
            Expression.RELATION(start, Operator.makeLessEq(Type.INTEGER()), exp, -1),
            Operator.makeAnd(Type.BOOLEAN()),
            Expression.RELATION(exp, Operator.makeLessEq(Type.INTEGER()), stop, -1))) :: guards;
      end if;
    end sparsityCondition;

    function sparsityGuard
      "x[e, f] -> x[if guard then e else 0, f], index 0 is no element in the generated pattern
      code. Only for dependencies with index subscripts only, else unguarded (more entries)."
      input output ComponentRef cref;
      input list<Expression> guards;
    protected
      list<Subscript> subs;
      Expression cond, e;
    algorithm
      if listEmpty(guards) or not ComponentRef.hasSubscripts(cref)
         or listLength(ComponentRef.subscriptsAllFlat(cref)) <> listLength(ComponentRef.getSubscripts(cref))
         or not List.all(ComponentRef.getSubscripts(cref), Subscript.isIndex)
         or listLength(ComponentRef.getSubscripts(cref)) <> listLength(Type.arrayDims(ComponentRef.nodeType(cref))) then
        return;
      end if;
      cond := List.reduce(guards, function sparsityAnd());
      Subscript.INDEX(index = e) :: subs := ComponentRef.getSubscripts(cref);
      cref := ComponentRef.setSubscripts(Subscript.INDEX(Expression.IF(Type.INTEGER(), cond, e, Expression.INTEGER(0))) :: subs, cref);
    end sparsityGuard;

    function sparsityAnd
      input Expression e1;
      input Expression e2;
      output Expression e = Expression.LBINARY(e1, Operator.makeAnd(Type.BOOLEAN()), e2);
    end sparsityAnd;

    function sparsityRecurrenceIterators
      "the iterators along which a recurrence reaches other elements: those of the subscripts that
      differ between the solved variable and its other elements, all if they can not be compared"
      input list<ComponentRef> var_crefs;
      input list<ComponentRef> deps;
      input UnorderedMap<ComponentRef, ComponentRef> origins;
      input list<ComponentRef> iter_names;
      output list<ComponentRef> rec_iters = {};
    protected
      ComponentRef d;
      list<Subscript> var_subs, dep_subs;
    algorithm
      for v in var_crefs loop
        var_subs := ComponentRef.subscriptsAllFlat(v);
        for dep in deps loop
          d := UnorderedMap.getOrDefault(dep, origins, dep);
          if ComponentRef.isEqual(ComponentRef.stripSubscriptsAll(d), ComponentRef.stripSubscriptsAll(v)) then
            dep_subs := ComponentRef.subscriptsAllFlat(d);
            if listLength(dep_subs) <> listLength(var_subs) then
              rec_iters := iter_names;
              return;
            end if;
            for tpl in List.zip(var_subs, dep_subs) loop
              if not Subscript.isEqual(Util.tuple21(tpl), Util.tuple22(tpl)) then
                for name in iter_names loop
                  if not List.contains(rec_iters, name, ComponentRef.isEqual) and
                    (Expression.containsCref(Subscript.toExp(Util.tuple21(tpl)), name) or Expression.containsCref(Subscript.toExp(Util.tuple22(tpl)), name)) then
                    rec_iters := name :: rec_iters;
                  end if;
                end for;
              end if;
            end for;
          end if;
        end for;
      end for;
      if listEmpty(rec_iters) then
        rec_iters := iter_names;
      end if;
    end sparsityRecurrenceIterators;

    function sparsityRecurrenceDep
      "the dependency of all elements a recurrence reaches: the subscripts with other iterators
      than the kept ones (of the equation, not of the recurrence) are whole"
      input output LocalDep dep;
      input list<ComponentRef> keep_iters;
    algorithm
      dep := (list(ComponentRef.mapSubscripts(c, function sparsityWholeIfIterator(keep_iters = keep_iters), true) for c in Util.tuple31(dep)), Util.tuple32(dep), Util.tuple33(dep));
    end sparsityRecurrenceDep;

    function sparsityWholeIfIterator
      input output Subscript sub;
      input list<ComponentRef> keep_iters;
    algorithm
      // the chain reaches all iterations, the guard of sparsityGuard does not apply
      sub := match sub
        local
          Expression e;
        case Subscript.INDEX(index = Expression.IF(trueBranch = e, falseBranch = Expression.INTEGER(value = 0))) then Subscript.INDEX(e);
        else sub;
      end match;
      if not Subscript.isWhole(sub) and UnorderedSet.any(Expression.extractCrefs(Subscript.toExp(sub)),
          function sparsityIsOtherIterator(keep_iters = keep_iters)) then
        sub := Subscript.WHOLE();
      end if;
    end sparsityWholeIfIterator;

    function sparsityIsOtherIterator
      input ComponentRef cref;
      input list<ComponentRef> keep_iters;
      output Boolean b = ComponentRef.isIterator(cref) and not List.contains(keep_iters, cref, ComponentRef.isEqual);
    end sparsityIsOtherIterator;

    function sparsityIsRecurrence
      "true if the equation depends on several elements of a variable it solves (its own and others)"
      input list<ComponentRef> var_crefs;
      input list<ComponentRef> deps;
      input UnorderedMap<ComponentRef, ComponentRef> origins;
      output Boolean b = false;
    protected
      list<ComponentRef> stripped = list(ComponentRef.stripSubscriptsAll(c) for c in var_crefs);
      UnorderedMap<ComponentRef, ComponentRef> elements = UnorderedMap.new<ComponentRef>(ComponentRef.hash, ComponentRef.isEqual) "variable -> first element";
      ComponentRef d, name;
      Option<ComponentRef> first;
    algorithm
      for dep in deps loop
        d := UnorderedMap.getOrDefault(dep, origins, dep);
        name := ComponentRef.stripSubscriptsAll(d);
        if List.contains(stripped, name, ComponentRef.isEqual) then
          first := UnorderedMap.get(name, elements);
          if isNone(first) then
            UnorderedMap.add(name, d, elements);
          elseif not ComponentRef.isEqual(Util.getOption(first), d) then
            b := true;
            return;
          end if;
        end if;
      end for;
    end sparsityIsRecurrence;

    function sparsityRowPositions
      "the rows of a for-equation that are whole arrays with a dimension for each frame get the
      position of the iteration as subscripts. Fails for ranges with steps and mapped frames."
      input list<ComponentRef> crefs;
      input Iterator iter;
      output Boolean ok = true;
      output list<ComponentRef> result = {};
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
      list<Subscript> subs;
      list<Subscript> pos = {};
      Expression e;
    algorithm
      (names, ranges, maps) := Iterator.getFrames(iter);
      ok := not listEmpty(names) and not List.any(maps, isSome);
      for tpl in List.zip(names, ranges) loop
        if not ok then
          break;
        end if;
        () := match Util.tuple22(tpl)
          local
            Expression start;
          case Expression.RANGE(start = start) guard(sparsityUnitStep(Util.tuple22(tpl))) algorithm
            e := SimplifyExp.simplify(Expression.BINARY(start, Operator.makeSub(Type.INTEGER()), Expression.INTEGER(1)));
            e := Expression.BINARY(Expression.fromCref(Util.tuple21(tpl)), Operator.makeSub(Type.INTEGER()), e);
            pos := Subscript.INDEX(SimplifyExp.simplify(e)) :: pos;
          then ();
          else algorithm
            ok := false;
          then ();
        end match;
      end for;
      pos := listReverse(pos);
      for cref in crefs loop
        if not ok then
          return;
        end if;
        subs := ComponentRef.getSubscripts(cref);
        if listEmpty(subs) and Type.dimensionCount(ComponentRef.nodeType(cref)) == listLength(pos)
           or List.all(subs, Subscript.isWhole) and listLength(subs) == listLength(pos) then
          result := ComponentRef.setSubscripts(pos, cref) :: result;
        elseif List.any(subs, Subscript.isWhole) then
          ok := false;
        else
          result := cref :: result;
        end if;
      end for;
      result := listReverse(result);
    end sparsityRowPositions;

    function sparsityUnitStep
      input Expression range;
      output Boolean b;
    algorithm
      b := match range
        case Expression.RANGE(step = NONE()) then true;
        case Expression.RANGE(step = SOME(Expression.INTEGER(1))) then true;
        else false;
      end match;
    end sparsityUnitStep;

    function sparsityRestrictIterator
      "the iterator restricted by the conditions. Not restricted if a range can not be
      intersected (only more rows), empty if the conditions hold for no iteration."
      input Iterator iter;
      input list<Condition> conditions;
      output Boolean nonEmpty = true;
      output Boolean restricted = false;
      output Iterator restricted_iter = iter;
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
      Integer k;
      ComponentRef name;
      Expression range, cond_range;
    algorithm
      (names, ranges, maps) := Iterator.getFrames(iter);
      for c in conditions loop
        (name, cond_range) := c;
        k := List.positionOnTrue(names, function ComponentRef.isEqual(cref2 = name));
        if k > 0 and isNone(listGet(maps, k)) then
          (nonEmpty, range) := sparsityIntersectRange(listGet(ranges, k), cond_range);
          if not nonEmpty then
            return;
          end if;
          if not Expression.isEqual(range, listGet(ranges, k)) then
            ranges := List.set(ranges, k, range);
            restricted := true;
          end if;
        end if;
      end for;
      if restricted then
        restricted_iter := Iterator.fromFrames(List.zip3(names, ranges, maps));
      end if;
    end sparsityRestrictIterator;

    function sparsityIntersectRange
      input Expression range;
      input Expression cond;
      output Boolean nonEmpty = true;
      output Expression result = range;
    protected
      Integer s1, e1, s2, e2;
      Expression start, stop;
    algorithm
      () := match (range, cond)
        case (Expression.RANGE(start = Expression.INTEGER(s1), step = NONE(), stop = Expression.INTEGER(e1)),
              Expression.RANGE(start = Expression.INTEGER(s2), stop = Expression.INTEGER(e2))) algorithm
          nonEmpty := max(s1, s2) <= min(e1, e2);
          if nonEmpty and (max(s1, s2) <> s1 or min(e1, e2) <> e1) then
            result := Expression.makeIntegerRange(max(s1, s2), 1, min(e1, e2));
          end if;
        then ();
        // a single value, e.g. x[N] of a resizable array
        case (_, Expression.RANGE(start = start, stop = stop)) guard(Expression.isEqual(start, stop)) algorithm
          nonEmpty := sparsitySliceContains(range, start);
          result := cond;
        then ();
        else ();
      end match;
    end sparsityIntersectRange;

    function sparsityIteratorOffset
      "i + c, c + i, i - c and i as (i, c, false), c - i as (i, c, true); c without iterators"
      input Expression exp;
      output Boolean ok = true;
      output ComponentRef iter = ComponentRef.EMPTY();
      output Expression offset = Expression.INTEGER(0);
      output Boolean negated = false;
    algorithm
      () := match exp
        case Expression.CREF() guard(ComponentRef.isIterator(exp.cref)) algorithm
          iter := exp.cref;
        then ();
        case Expression.BINARY(exp1 = Expression.CREF(cref = iter), operator = Operator.OPERATOR(op = Op.ADD), exp2 = offset)
          guard(ComponentRef.isIterator(iter) and not sparsityHasIterator(offset)) then ();
        case Expression.BINARY(exp1 = offset, operator = Operator.OPERATOR(op = Op.ADD), exp2 = Expression.CREF(cref = iter))
          guard(ComponentRef.isIterator(iter) and not sparsityHasIterator(offset)) then ();
        case Expression.BINARY(exp1 = Expression.CREF(cref = iter), operator = Operator.OPERATOR(op = Op.SUB), exp2 = offset)
          guard(ComponentRef.isIterator(iter) and not sparsityHasIterator(offset)) algorithm
          offset := Expression.negate(offset);
        then ();
        case Expression.BINARY(exp1 = offset, operator = Operator.OPERATOR(op = Op.SUB), exp2 = Expression.CREF(cref = iter))
          guard(ComponentRef.isIterator(iter) and not sparsityHasIterator(offset)) algorithm
          negated := true;
        then ();
        case Expression.MULTARY(operator = Operator.OPERATOR(op = Op.ADD)) algorithm
          (ok, iter, offset, negated) := sparsityMultaryOffset(exp);
        then ();
        else algorithm
          ok := false;
        then ();
      end match;
    end sparsityIteratorOffset;

    function sparsityHasIterator
      input Expression exp;
      output Boolean b = Expression.contains(exp, Expression.isIterator);
    end sparsityHasIterator;

    function sparsitySubHasIterator
      input Subscript sub;
      output Boolean b = not Subscript.isWhole(sub) and sparsityHasIterator(Subscript.toExp(sub));
    end sparsitySubHasIterator;

    function sparsityCrefHasIterator
      input ComponentRef cref;
      output Boolean b = List.any(ComponentRef.subscriptsAllFlat(cref), sparsitySubHasIterator);
    end sparsityCrefHasIterator;

    function sparsityBindIterations
      "The dependencies of some iterations of a for-equation in an algebraic loop, with its
      iterators replaced by their values (symbolic for resizable ranges). Unchanged and false
      if an iteration can not be bound."
      input Pointer<Equation> eqn;
      input list<Integer> indices;
      input output UnorderedMap<ComponentRef, Dependency> deps;
      input output UnorderedSet<ComponentRef> reps;
      output Boolean bound = false;
    protected
      Iterator iter = Equation.getForIterator(Pointer.access(eqn));
      Integer size;
      Option<UnorderedMap<ComponentRef, Expression>> values;
      UnorderedMap<ComponentRef, Expression> value_map;
      UnorderedMap<ComponentRef, Dependency> new_deps = UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
      UnorderedSet<ComponentRef> new_reps = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    algorithm
      if Iterator.isEmpty(iter) then
        return;
      end if;
      size := Iterator.size(iter, true);
      // an empty slice is the whole equation, a single iteration can be bound as well
      if listEmpty(indices) and size == 1 then
        indices := {0};
      end if;
      if listEmpty(indices) or Equation.size(eqn, true) <> size or (listLength(indices) >= size and size > 1) then
        return;
      end if;
      for idx in UnorderedSet.unique_list(indices, Util.id, intEq) loop
        values := Resizable.pointValues(iter, idx);
        if isNone(values) then
          return;
        end if;
        SOME(value_map) := values;
        for tpl in UnorderedMap.toList(deps) loop
          UnorderedMap.add(Resizable.bindCref(Util.tuple21(tpl), value_map), Util.tuple22(tpl), new_deps);
        end for;
        for c in UnorderedSet.toList(reps) loop
          UnorderedSet.add(Resizable.bindCref(c, value_map), new_reps);
        end for;
      end for;
      deps := new_deps;
      reps := new_reps;
      bound := true;
    end sparsityBindIterations;

    function sparsityLoopRows
      "The rows of an algebraic loop are the elements it solves, e.g. der(x)[1] and
      der(x)[N]. Elements selected by the iterators of an equation give the whole array."
      input StrongComponent comp;
      input list<ComponentRef> pder_crefs;
      output list<ComponentRef> rows;
    protected
      ComponentRef base;
      list<ComponentRef> whole = {};
      UnorderedSet<ComponentRef> pder_set = UnorderedSet.fromList(pder_crefs, ComponentRef.hash, ComponentRef.isEqual);
      UnorderedSet<ComponentRef> whole_set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
      UnorderedSet<ComponentRef> row_bases = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    algorithm
      rows := {};
      for cref in StrongComponent.getSolvedCrefs(comp) loop
        base := ComponentRef.stripSubscriptsAll(cref);
        if UnorderedSet.contains(base, pder_set) then
          if sparsityCrefHasIterator(cref) or not ComponentRef.hasSubscripts(cref) then
            whole := base :: whole;
            UnorderedSet.add(base, whole_set);
          else
            rows := cref :: rows;
            UnorderedSet.add(base, row_bases);
          end if;
        end if;
      end for;
      // variables without a solved element keep all rows
      for cref in pder_crefs loop
        if not UnorderedSet.contains(cref, row_bases) then
          whole := cref :: whole;
          UnorderedSet.add(cref, whole_set);
        end if;
      end for;
      rows := list(c for c guard not UnorderedSet.contains(ComponentRef.stripSubscriptsAll(c), whole_set) in rows);
      rows := UnorderedSet.unique_list(listAppend(whole, rows), ComponentRef.hash, ComponentRef.isEqual);
    end sparsityLoopRows;

    function sparsityDifference
      "a - b, simplified"
      input Expression a;
      input Expression b;
      output Expression d;
    algorithm
      d := match (a, b)
        local
          Integer va, vb;
        case (Expression.INTEGER(value = va), Expression.INTEGER(value = vb)) then Expression.INTEGER(va - vb);
        else sparsitySimplify(Expression.BINARY(a, Operator.makeSub(Type.INTEGER()), b));
      end match;
    end sparsityDifference;

    function sparsityPlus
      "e + k, simplified"
      input Expression e;
      input Integer k;
      output Expression res;
    algorithm
      res := match e
        local
          Integer v;
        case Expression.INTEGER(value = v) then Expression.INTEGER(v + k);
        else sparsitySimplify(if k < 0 then Expression.BINARY(e, Operator.makeSub(Type.INTEGER()), Expression.INTEGER(-k))
          else Expression.BINARY(e, Operator.makeAdd(Type.INTEGER()), Expression.INTEGER(k)));
      end match;
    end sparsityPlus;

    function sparsitySimplify
      "with the sums combined, so that equal subscripts (e.g. 1 + i - 1 and i) are equal crefs"
      input output Expression exp;
    algorithm
      exp := SimplifyExp.simplify(exp);
      exp := SimplifyExp.combineBinaries(exp);
      exp := SimplifyExp.simplify(exp);
    end sparsitySimplify;

    function sparsityWholeLastIfUnbound
      input output ComponentRef cref;
      input UnorderedMap<ComponentRef, Expression> bindings;
    protected
      list<Subscript> subs = listReverse(ComponentRef.subscriptsAllFlat(cref));
      Subscript last;
    algorithm
      if listEmpty(subs) then
        return;
      end if;
      last :: subs := subs;
      if sparsityIsUnboundIndex(last, bindings) and not List.any(subs, function sparsityIsUnboundIndex(bindings = bindings))
         and List.all(subs, Subscript.isIndex) then
        cref := ComponentRef.mapSubscripts(cref, function sparsityWholeIfUnbound(bindings = bindings));
      end if;
    end sparsityWholeLastIfUnbound;

    function sparsityWholeIfUnbound
      input output Subscript sub;
      input UnorderedMap<ComponentRef, Expression> bindings;
    algorithm
      if sparsityIsUnboundIndex(sub, bindings) then
        sub := Subscript.WHOLE();
      end if;
    end sparsityWholeIfUnbound;

    function sparsityIsUnboundIndex
      input Subscript sub;
      input UnorderedMap<ComponentRef, Expression> bindings;
      output Boolean b;
    algorithm
      b := match sub
        case Subscript.INDEX() then UnorderedSet.any(Expression.extractCrefs(sub.index),
          function sparsityIsUnboundIterator(bindings = bindings));
        else false;
      end match;
    end sparsityIsUnboundIndex;

    function sparsityIsUnboundIterator
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, Expression> bindings;
      output Boolean b = ComponentRef.isIterator(cref) and not UnorderedMap.contains(cref, bindings);
    end sparsityIsUnboundIterator;

    function sparsityHasUnbound
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, Expression> bindings;
      output Boolean b = false;
    algorithm
      // whole dimension subscripts (:) have no expression to check
      for sub in list(s for s guard(not Subscript.isWhole(s)) in ComponentRef.subscriptsAllFlat(cref)) loop
        for c in UnorderedSet.toList(Expression.extractCrefs(Subscript.toExp(sub))) loop
          if ComponentRef.isIterator(c) and not UnorderedMap.contains(c, bindings) then
            b := true;
            return;
          end if;
        end for;
      end for;
    end sparsityHasUnbound;

    function sparsityMultaryOffset
      "a sum with one iterator, which may be subtracted, and terms without iterators"
      input Expression exp;
      output Boolean ok = false;
      output ComponentRef iter = ComponentRef.EMPTY();
      output Expression offset = Expression.INTEGER(0);
      output Boolean negated = false;
    protected
      list<Expression> its, inv_its, rest, inv_rest;
    algorithm
      () := match exp
        case Expression.MULTARY() algorithm
          (its, rest) := List.splitOnTrue(exp.arguments, sparsityIsIteratorExp);
          (inv_its, inv_rest) := List.splitOnTrue(exp.inv_arguments, sparsityIsIteratorExp);
          if listLength(its) + listLength(inv_its) == 1 then
            negated := listEmpty(its);
            iter := Expression.toCref(listHead(if negated then inv_its else its));
            offset := Expression.MULTARY(rest, inv_rest, exp.operator);
            ok := not sparsityHasIterator(offset);
          end if;
        then ();
        else ();
      end match;
    end sparsityMultaryOffset;

    function sparsityIsIteratorExp
      input Expression exp;
      output Boolean b = Expression.isCref(exp) and ComponentRef.isIterator(Expression.toCref(exp));
    end sparsityIsIteratorExp;

    function sparsityBind
      input output Expression exp;
      input UnorderedMap<ComponentRef, Expression> bindings;
    algorithm
      exp := match exp
        case Expression.CREF() guard(UnorderedMap.contains(exp.cref, bindings))
        then UnorderedMap.getSafe(exp.cref, bindings, sourceInfo());
        else exp;
      end match;
    end sparsityBind;

    function sparsityInBounds
      "false if a literal subscript is outside of its dimension"
      input ComponentRef cref;
      output Boolean b = true;
    algorithm
      b := match cref
        local
          list<Dimension> dims;
        case ComponentRef.CREF() algorithm
          dims := Type.arrayDims(cref.ty);
          if listLength(dims) == listLength(cref.subscripts) then
            for tpl in List.zip(cref.subscripts, dims) loop
              () := match tpl
                local
                  Expression e;
                  Dimension d;
                case (Subscript.INDEX(index = e), d) guard(Expression.isInteger(e) and Dimension.isKnown(d)) algorithm
                  // the size of a resizable dimension is only known at runtime
                  if Expression.integerValue(e) < 1 or (not Dimension.isResizable(d) and Expression.integerValue(e) > Dimension.size(d)) then
                    b := false;
                  end if;
                then ();
                else ();
              end match;
            end for;
          end if;
        then b and sparsityInBounds(cref.restCref);
        else true;
      end match;
    end sparsityInBounds;

    type SliceAlias = tuple<Expression, Expression, ComponentRef, Expression> "solved start, solved stop, seed, seed start";
    type SliceAliases = list<SliceAlias>;

    function sparsityAddSliceAlias
      "remembers x[a:b] = y[c:d] (or whole arrays) of an inner equation solved for x,
      so that x[e] can be resolved to y[e - a + c] instead of all of y"
      input Equation eqn;
      input list<ComponentRef> tmp_crefs;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedMap<ComponentRef, SliceAliases> slice_map;
    protected
      ComponentRef lhs, rhs;
    algorithm
      () := match eqn
        case Equation.ARRAY_EQUATION(lhs = Expression.CREF(cref = lhs), rhs = Expression.CREF(cref = rhs)) algorithm
          sparsityAddSliceAlias2(lhs, rhs, tmp_crefs, seed_set, slice_map);
          sparsityAddSliceAlias2(rhs, lhs, tmp_crefs, seed_set, slice_map);
        then ();
        else ();
      end match;
    end sparsityAddSliceAlias;

    function sparsityAddSliceAlias2
      input ComponentRef solved;
      input ComponentRef seed;
      input list<ComponentRef> tmp_crefs;
      input UnorderedSet<ComponentRef> seed_set;
      input UnorderedMap<ComponentRef, SliceAliases> slice_map;
    protected
      ComponentRef solved_base = ComponentRef.stripSubscriptsAll(solved);
      ComponentRef seed_base = ComponentRef.stripSubscriptsAll(seed);
      Boolean ok1, ok2;
      Expression start1, stop1, start2, stop2;
    algorithm
      if not List.any(tmp_crefs, function sparsitySameBase(base = solved_base)) or not UnorderedSet.contains(seed_base, seed_set) then
        return;
      end if;
      (ok1, start1, stop1) := sparsitySliceBounds(solved);
      (ok2, start2, stop2) := sparsitySliceBounds(seed);
      // the sides of an array equation have the same size, only literal bounds can be checked
      if ok1 and ok2 and not (List.all({start1, stop1, start2, stop2}, Expression.isInteger)
         and Expression.integerValue(stop1) - Expression.integerValue(start1) <> Expression.integerValue(stop2) - Expression.integerValue(start2)) then
        UnorderedMap.add(solved_base, (start1, stop1, seed_base, start2) :: UnorderedMap.getOrDefault(solved_base, slice_map, {}), slice_map);
      end if;
    end sparsityAddSliceAlias2;

    function sparsitySameBase
      input ComponentRef cref;
      input ComponentRef base;
      output Boolean b = ComponentRef.isEqual(ComponentRef.stripSubscriptsAll(cref), base);
    end sparsitySameBase;

    function sparsitySliceBounds
      "bounds of a one-dimensional variable or a unit step slice of it"
      input ComponentRef cref;
      output Boolean ok = false;
      output Expression start = Expression.INTEGER(1);
      output Expression stop = Expression.INTEGER(0);
    protected
      Type ty = ComponentRef.getSubscriptedType(ComponentRef.stripSubscriptsAll(cref));
      list<Subscript> subs = ComponentRef.subscriptsAllFlat(cref);
      Integer istart, istep, istop;
      Expression size;
    algorithm
      if Type.dimensionCount(ty) <> 1 or listLength(subs) <> listLength(ComponentRef.getSubscripts(cref)) then
        return;
      end if;
      if Type.hasKnownSize(ty) then
        size := Expression.INTEGER(Type.sizeOf(ty));
      else
        size := match Type.arrayDims(ty)
          local
            Dimension dim;
          case {dim as Dimension.RESIZABLE()} then Dimension.sizeExp(dim);
          case {dim as Dimension.EXP()} then Dimension.sizeExp(dim);
          else Expression.EMPTY(Type.INTEGER());
        end match;
      end if;
      (ok, start, stop) := match subs
        local
          Expression range;
          list<Subscript> indices;
        case {} then (not Expression.isEmpty(size), Expression.INTEGER(1), size);
        case {Subscript.WHOLE()} then (not Expression.isEmpty(size), Expression.INTEGER(1), size);
        case {Subscript.SLICE(slice = range as Expression.RANGE())} guard(Expression.isLiteral(range)) algorithm
          (istart, istep, istop) := Expression.getIntegerRange(range, false);
        then (istep == 1, Expression.INTEGER(istart), Expression.INTEGER(istop));
        case {Subscript.SLICE(slice = range as Expression.RANGE())}
          guard(Util.applyOptionOrDefault(range.step, function Expression.isEqual(exp2 = Expression.INTEGER(1)), true))
        then (true, range.start, range.stop);
        case {Subscript.SLICE(slice = range as Expression.ARRAY())}
        then sparsityConsecutive(Expression.arrayElementList(range));
        case {Subscript.EXPANDED_SLICE(indices = indices)}
        then sparsityConsecutive(list(Subscript.toExp(sub) for sub in indices));
        else (false, start, stop);
      end match;
    end sparsitySliceBounds;

    function sparsityConsecutive
      input list<Expression> indices;
      output Boolean ok;
      output Expression start_exp;
      output Expression stop_exp;
    protected
      Integer start = 0, stop = 0;
    algorithm
      (ok, start, stop) := sparsityConsecutive2(indices);
      start_exp := Expression.INTEGER(start);
      stop_exp := Expression.INTEGER(stop);
    end sparsityConsecutive;

    function sparsityConsecutive2
      input list<Expression> indices;
      output Boolean ok = true;
      output Integer start = 0;
      output Integer stop = 0;
    algorithm
      for index in indices loop
        if not Expression.isInteger(index) then
          ok := false;
          return;
        end if;
        if stop == 0 then
          start := Expression.integerValue(index);
        elseif Expression.integerValue(index) <> stop + 1 then
          ok := false;
          return;
        end if;
        stop := Expression.integerValue(index);
      end for;
      ok := stop > 0;
    end sparsityConsecutive2;

    function sparsitySliceAliasDeps
      "x[e] with a slice alias x[a:b] = y[c:d] -> y[e - a + c]"
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, SliceAliases> slice_map;
      output list<ComponentRef> deps = {};
    protected
      list<SliceAlias> aliases;
      Expression start1, stop1, start2, index;
      ComponentRef seed;
    algorithm
      aliases := UnorderedMap.getOrDefault(ComponentRef.stripSubscriptsAll(cref), slice_map, {});
      if listEmpty(aliases) or listLength(ComponentRef.subscriptsAllFlat(cref)) <> listLength(ComponentRef.getSubscripts(cref)) then
        return;
      end if;
      _ := match ComponentRef.getSubscripts(cref)
        case {Subscript.INDEX(index = index)} algorithm
          for alias in aliases loop
            (start1, stop1, seed, start2) := alias;
            if not (Expression.isInteger(index) and (
                 Expression.isInteger(start1) and Expression.integerValue(index) < Expression.integerValue(start1) or
                 Expression.isInteger(stop1) and Expression.integerValue(index) > Expression.integerValue(stop1))) then
              deps := ComponentRef.setSubscripts({Subscript.INDEX(SimplifyExp.simplify(Expression.BINARY(
                Expression.BINARY(index, Operator.makeAdd(Type.INTEGER()), start2),
                Operator.makeSub(Type.INTEGER()), start1)))}, seed) :: deps;
            end if;
          end for;
        then ();
        else ();
      end match;
    end sparsitySliceAliasDeps;

    function sparsityExpandForeignIterators
      "a dependency with iterators of another (inner) equation depends on all its seed elements"
      input ComponentRef cref;
      input UnorderedSet<ComponentRef> own_iters;
      input UnorderedMap<ComponentRef, list<ComponentRef>> seed_elements "base name -> element seeds";
      output list<ComponentRef> crefs = {cref};
    protected
      ComponentRef base;
      Type ty;
    algorithm
      if not List.all(ComponentRef.subscriptsAllFlat(cref), function sparsityIsOwnSubscript(own_iters = own_iters)) then
        base := ComponentRef.stripSubscriptsAll(cref);
        if UnorderedMap.contains(base, seed_elements) then
          crefs := UnorderedMap.getSafe(base, seed_elements, sourceInfo());
        else
          ty := ComponentRef.getSubscriptedType(base);
          // the elements of a resizable array are only known at runtime
          crefs := if Type.isArray(ty) and not Type.isResizable(ty) and Type.sizeOf(ty) <= Flags.getConfigInt(Flags.MAX_ARRAY_EXPANSION) then ComponentRef.scalarizeAll(base, false) else {base};
        end if;
      end if;
    end sparsityExpandForeignIterators;

    function sparsityIsOwnSubscript
      input Subscript sub;
      input UnorderedSet<ComponentRef> own_iters;
      output Boolean b = Subscript.isLiteral(sub) or Subscript.isWhole(sub) or Subscript.isSliced(sub)
        or UnorderedSet.all(Expression.extractCrefs(Subscript.toExp(sub)), function sparsityIsOwnCref(own_iters = own_iters));
    end sparsityIsOwnSubscript;

    function sparsityIsOwnCref
      "an iterator of this equation or a parameter (x[N])"
      input ComponentRef cref;
      input UnorderedSet<ComponentRef> own_iters;
      output Boolean b = UnorderedSet.contains(cref, own_iters) or not ComponentRef.isIterator(cref);
    end sparsityIsOwnCref;

    function sparsityAddInner
      "sliced inner variables are also added by their name, later equations might use other slices of them.
      entries are merged, several components can solve parts of the same variable"
      input ComponentRef cref;
      input list<ComponentRef> deps;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_map;
      input UnorderedMap<ComponentRef, list<ComponentRef>> inner_keys "name -> the crefs its slices are solved as, once per component";
      input UnorderedMap<ComponentRef, UnorderedSet<ComponentRef>> inner_sets "name -> the entries of inner_map for it, merged by its slices";
      input Boolean unique = false "deps has no duplicates and can be shared";
    protected
      ComponentRef stripped = ComponentRef.stripSubscriptsAll(cref);
      list<ComponentRef> existing = UnorderedMap.getOrDefault(cref, inner_map, {});
      list<ComponentRef> added = {};
      UnorderedSet<ComponentRef> set;
    algorithm
      // several components can solve slices of the same variable with the same cref (e.g. x[$i1])
      UnorderedMap.add(cref, if unique and listEmpty(existing) then deps
        else UnorderedSet.unique_list(listAppend(deps, existing), ComponentRef.hash, ComponentRef.isEqual), inner_map);
      if ComponentRef.isEqual(stripped, cref) then
        UnorderedMap.remove(stripped, inner_sets);
      else
        // the set keeps the merge linear in the number of slices
        existing := UnorderedMap.getOrDefault(stripped, inner_map, {});
        set := match UnorderedMap.get(stripped, inner_sets)
          case SOME(set) then set;
          else algorithm
            set := UnorderedSet.fromList(existing, ComponentRef.hash, ComponentRef.isEqual);
            UnorderedMap.add(stripped, set, inner_sets);
          then set;
        end match;
        for d in deps loop
          if not UnorderedSet.contains(d, set) then
            UnorderedSet.add(d, set);
            added := d :: added;
          end if;
        end for;
        UnorderedMap.add(stripped, List.append_reverse(added, existing), inner_map);
      end if;
      // every component that solves (a part of) the variable, also as a whole (e.g. an algebraic loop)
      UnorderedMap.add(stripped, cref :: UnorderedMap.getOrDefault(stripped, inner_keys, {}), inner_keys);
    end sparsityAddInner;

    function sparsityRemoveCovered
      "removes the dependencies of a row on elements (x[i]) that a dependency on all
      elements of the same variable (x) covers."
      input UnorderedMap<ComponentRef, Dependency> dep_map;
      input UnorderedSet<ComponentRef> rep_set;
    protected
      type Crefs = list<ComponentRef>;
      UnorderedMap<ComponentRef, Crefs> covering = UnorderedMap.new<Crefs>(ComponentRef.hash, ComponentRef.isEqual);
      ComponentRef cref, name;
      Dependency dep;
    algorithm
      for tpl in UnorderedMap.toList(dep_map) loop
        (cref, dep) := tpl;
        cref := ComponentRef.fillSubscripts(cref);
        if sparsityCoversAll(cref, dep, UnorderedSet.contains(Util.tuple21(tpl), rep_set)) then
          name := ComponentRef.stripSubscriptsAll(cref);
          UnorderedMap.add(name, cref :: UnorderedMap.getOrDefault(name, covering, {}), covering);
        end if;
      end for;
      if UnorderedMap.isEmpty(covering) then
        return;
      end if;
      for key in UnorderedMap.keyList(dep_map) loop
        cref := ComponentRef.fillSubscripts(key);
        if List.any(UnorderedMap.getOrDefault(ComponentRef.stripSubscriptsAll(cref), covering, {}), function sparsityCovers(cref = cref)) then
          UnorderedMap.remove(key, dep_map);
          UnorderedSet.remove(key, rep_set);
        end if;
      end for;
    end sparsityRemoveCovered;

    function sparsityCoversAll
      "a dependency with whole subscripts covers all their elements, except a regular
      dependency on a whole one-dimensional array, which code generation treats
      elementwise."
      input ComponentRef cref "with filled subscripts";
      input Dependency dep;
      input Boolean repeated;
      output Boolean b;
    protected
      list<Subscript> subs = ComponentRef.subscriptsAllFlat(cref);
    algorithm
      b := List.any(subs, Subscript.isWhole) and (repeated or listLength(subs) <> 1 or listEmpty(dep.kinds)
        or Dependency.isReductionKind(listHead(dep.kinds)));
    end sparsityCoversAll;

    function sparsityCovers
      input ComponentRef cover "with filled subscripts";
      input ComponentRef cref "with filled subscripts";
      output Boolean b;
    protected
      list<Subscript> cover_subs = ComponentRef.subscriptsAllFlat(cover);
      list<Subscript> subs = ComponentRef.subscriptsAllFlat(cref);
    algorithm
      b := not ComponentRef.isEqual(cover, cref) and listLength(cover_subs) == listLength(subs)
        and List.all(list(Subscript.isWhole(c) or Subscript.isEqual(c, s) threaded for c in cover_subs, s in subs), Util.id);
    end sparsityCovers;

    function upgrade
      "upgrades a matrix using the information provided by the full matrix"
      input output Matrix adj;
      input Matrix full;
      input UnorderedMap<ComponentRef, Integer> vars_map;
      input UnorderedMap<ComponentRef, Integer> eqns_map;
      input EquationPointers eqns;
      input MatrixStrictness st;
      input Iterator iter = Iterator.EMPTY();
    algorithm
      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(StringUtil.headline_1("Upgrading from [" + strictnessString(getStrictness(adj)) + "] to [" + strictnessString(st) +"]") + "\n");
      end if;

      adj := match full
        local
          Integer min, max;
          IntMatrix.Builder builder;
          list<Integer> indices;

        case EMPTY() then EMPTY(st);

        case FULL() algorithm
          // empty matrices can have a strictness if we want to expand them, in this case ignore and overwrite
          // min is the rank the matrix already contains, -1 for an empty one
          if isEmpty(adj) then
            min := -1;
            adj := initialize(full.mapping, st);
          else
            min := Solvability.rank(Solvability.fromStrictness(getStrictness(adj)));
          end if;
          max := Solvability.rank(Solvability.fromStrictness(st));

          adj := match adj
            local
              Matrix result;
              list<ComponentRef> filtered;
              array<UnorderedSet<ComponentRef>> occ;
              array<UnorderedMap<ComponentRef, Dependency>> dep;
              array<UnorderedMap<ComponentRef, Solvability>> sol;
              array<UnorderedSet<ComponentRef>> rep;

            // default case
            case FINAL() algorithm
              // only do if valid upgrade otherwise create from scratch and issue warning if failtrace is activated
              if max == min then
                result := adj;
              elseif max > min then
                (occ, dep, sol, rep) := (full.occurrences, full.dependencies, full.solvabilities, full.repetitions);
                indices := UnorderedMap.valueList(eqns_map);
                builder := IntMatrix.toBuilder(adj.m, estimateEntries(occ, adj.mapping, indices, eqns), true);
                for index in indices loop
                  filtered := Solvability.filter(UnorderedSet.toList(occ[index]), sol[index], vars_map, min + 1, max);
                  // upgrade the row and all meta data
                  upgradeRow(EquationPointers.getEqnAt(eqns, index), index, filtered, dep[index], rep[index], vars_map, vars_map, builder, adj.mapping, adj.modes, iter);
                end for;
                adj.m  := IntMatrix.fromBuilder(builder, IntMatrix.rows(adj.m));
                adj.mT := IntMatrix.transpose(adj.m, arrayLength(adj.mapping.var_StA));
                result := adj;
              else
                if Flags.isSet(Flags.FAILTRACE) then
                  Error.addCompilerWarning("Invalid matrix upgrade request. Cannot upgrade matrix of type "
                    + Solvability.toString(Solvability.fromStrictness(getStrictness(adj))) + " to type "
                    + Solvability.toString(Solvability.fromStrictness(st)) + ". The new matrix will be
                    created from using only the full adjacency matrix.");
                end if;
                result := fullToFinal(full, vars_map, eqns_map, eqns, st, iter);
              end if;
            then result;

            // if its still empty even after initializing it, there are no variables or equations
            case EMPTY() then adj;

            // cannot upgrade a full matrix
            case FULL() algorithm
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong matrix type for the 1st input.
                Expected: final or empty, Got :" + strictnessString(getStrictness(adj)) + "."});
            then fail();
          end match;
        then adj;

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong matrix type for the 2nd input.
            Expected: full, Got :" + strictnessString(getStrictness(full)) + "."});
        then fail();
      end match;

      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(toString(adj, "Final") + "\n");
      end if;
    end upgrade;

    function equalRows
      "equation index -> index of the equal equation in seed_eqns, 0 if none.
      Its rows in a final matrix over (seed_eqns, seed_vars) are its rows in one
      over (eqns, vars), so nothing is shared unless the variables are the same
      in the same order."
      input EquationPointers seed_eqns;
      input VariablePointers seed_vars;
      input EquationPointers eqns;
      input VariablePointers vars;
      output array<Integer> seed_index = arrayCreate(EquationPointers.lastUsedIndex(eqns), 0);
    protected
      Integer n = VariablePointers.size(vars), i;
      Pointer<Equation> seed_eqn;
    algorithm
      if n <> VariablePointers.size(seed_vars) or n <> VariablePointers.lastUsedIndex(vars) or n <> VariablePointers.lastUsedIndex(seed_vars) then return; end if;
      for j in 1:n loop
        if not referenceEq(VariablePointers.getVarAt(vars, j), VariablePointers.getVarAt(seed_vars, j)) then return; end if;
      end for;
      for eqn in EquationPointers.toList(eqns) loop
        i := EquationPointers.getEqnIndex(seed_eqns, Equation.getEqnName(eqn));
        if i > 0 then
          seed_eqn := EquationPointers.getEqnAt(seed_eqns, i);
          if Equation.isEqual(Pointer.access(eqn), Pointer.access(seed_eqn)) then
            seed_index[EquationPointers.getEqnIndex(eqns, Equation.getEqnName(eqn))] := i;
          end if;
        end if;
      end for;
    end equalRows;

    function upgradeFrom
      "upgrade, taking the rows of equations with a seed_index (see equalRows)
      from seed, a final matrix of strictness st that shares its variables"
      input output Matrix adj;
      input Matrix full;
      input UnorderedMap<ComponentRef, Integer> vars_map;
      input UnorderedMap<ComponentRef, Integer> eqns_map;
      input EquationPointers eqns;
      input MatrixStrictness st;
      input Matrix seed;
      input array<Integer> seed_index;
    protected
      Integer min, max, rows, eqn_start, eqn_size, seed_start, own_entries = 0, shared_entries = 0;
      Boolean fresh = isEmpty(adj);
      IntMatrix m, own_m;
      IntMatrix.Builder builder;
      list<Integer> own = {};
      list<ComponentRef> filtered;
      array<Integer> data, aux, seed_data, seed_aux, seen;
      IntMatrix.CopyMap seed_map, own_map;
    algorithm
      max := Solvability.rank(Solvability.fromStrictness(st));
      min := if fresh then -1 else Solvability.rank(Solvability.fromStrictness(getStrictness(adj)));
      adj := match (adj, full, seed)
        case (_, FULL(), FINAL()) guard(min < max) algorithm
          if fresh then
            adj := initialize(full.mapping, st);
          end if;
          adj := match adj
            case FINAL() algorithm
              if fresh then
                adj.modes := Vector.copy(seed.modes);
              end if;
              rows := IntMatrix.rows(adj.m);
              for index in UnorderedMap.valueList(eqns_map) loop
                (eqn_start, eqn_size) := adj.mapping.eqn_AtS[index];
                if seed_index[index] > 0 then
                  (seed_start, _) := seed.mapping.eqn_AtS[seed_index[index]];
                  for k in 0:eqn_size - 1 loop
                    shared_entries := shared_entries + IntMatrix.rowLength(seed.m, seed_start + k);
                  end for;
                else
                  own := index :: own;
                  own_entries := own_entries + estimateEntries(full.occurrences, adj.mapping, {index}, eqns);
                end if;
              end for;
              own := listReverse(own);

              // the own rows are built the way upgrade builds all rows
              builder := IntMatrix.newBuilder(own_entries, true);
              seen := arrayCreate(IntMatrix.storedCount(adj.m) + 1, 0);
              for index in own loop
                (eqn_start, eqn_size) := adj.mapping.eqn_AtS[index];
                for k in eqn_size - 1:-1:0 loop
                  IntMatrix.builderAddRowOf(builder, eqn_start + k, adj.m, eqn_start + k, seen);
                end for;
              end for;
              for index in own loop
                filtered := Solvability.filter(UnorderedSet.toList(full.occurrences[index]), full.solvabilities[index], vars_map, min + 1, max);
                upgradeRow(EquationPointers.getEqnAt(eqns, index), index, filtered, full.dependencies[index], full.repetitions[index], vars_map, vars_map, builder, adj.mapping, adj.modes);
              end for;
              own_m := IntMatrix.fromBuilder(builder, rows);

              m := IntMatrix.new(rows);
              IntMatrix.reserveData(m, intMin(shared_entries, IntMatrix.storedCount(seed.m)) + IntMatrix.storedCount(own_m), true);
              seed_map := IntMatrix.newCopyMap(seed.m);
              own_map := IntMatrix.newCopyMap(own_m);
              data := IntMatrix.entries(own_m);
              aux := IntMatrix.payload(own_m);
              seed_data := IntMatrix.entries(seed.m);
              seed_aux := IntMatrix.payload(seed.m);
              if arrayLength(seed_aux) == 0 then
                seed_aux := arrayCreate(arrayLength(seed_data), 0);
              end if;
              for index in UnorderedMap.valueList(eqns_map) loop
                (eqn_start, eqn_size) := adj.mapping.eqn_AtS[index];
                if seed_index[index] > 0 then
                  (seed_start, _) := seed.mapping.eqn_AtS[seed_index[index]];
                  for k in 0:eqn_size - 1 loop
                    IntMatrix.copyRow(seed.m, seed_start + k, seed_data, seed_aux, m, eqn_start + k, seed_map);
                  end for;
                else
                  for k in 0:eqn_size - 1 loop
                    IntMatrix.copyRow(own_m, eqn_start + k, data, aux, m, eqn_start + k, own_map);
                  end for;
                end if;
              end for;
              adj.m  := m;
              adj.mT := IntMatrix.transpose(m, arrayLength(adj.mapping.var_StA));
            then adj;
            else adj;
          end match;
        then adj;
        else upgrade(adj, full, vars_map, eqns_map, eqns, st);
      end match;
    end upgradeFrom;

    function expand
      "expands the adjacency matrix adj with new information provided by vn and en.
      If necessary it also expands the full matrix."
      input output Matrix adj                             "adjancency matrix to be expanded";
      input output Matrix full                            "full matrix having all information";
      input UnorderedMap<ComponentRef, Integer> vo, vn    "old and new variable index map";
      input UnorderedMap<ComponentRef, Integer> eo, en    "old and new equation index map";
      input VariablePointers vars                         "all variables, containing new and old";
      input EquationPointers eqns                         "all equations, containing new and old";
      input Partition.Kind kind;
    protected
      Integer size_vo, size_vn, size_eo, size_en; //only for debugging
    algorithm
      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        size_vo := sum(ComponentRef.size(var, true) for var in UnorderedMap.keyList(vo));
        size_vn := sum(ComponentRef.size(var, true) for var in UnorderedMap.keyList(vn)) + size_vo;
        size_eo := sum(ComponentRef.size(eqn, true) for eqn in UnorderedMap.keyList(eo));
        size_en := sum(ComponentRef.size(eqn, true) for eqn in UnorderedMap.keyList(en)) + size_eo;
        print(StringUtil.headline_1("Expanding from size [vars: " + intString(size_vo) + "| eqns: " + intString(size_eo) + "] to [vars: " + intString(size_vn) + "| eqns: " + intString(size_en) +  "]") + "\n");
      end if;

      // check if full has to be expanded
      full := match full
        case FULL() guard(EquationPointers.size(eqns) > arrayLength(full.equation_names))
          then expandFull(full, vo, vn, eo, en, vars, eqns, kind);
        else full;
      end match;

      adj := match (adj, full)
        local
          Matrix new;
          Integer rank, max_index_eq, max_index_var, eqn_scalar_size;
          list<ComponentRef> filtered;
          list<Integer> eo_lst, en_lst;
          IntMatrix.Builder builder;
          UnorderedMap<ComponentRef, Integer> v = vo;

        // if the matrix is empty, initialize it first
        case (EMPTY(), FULL()) algorithm
          new := initialize(full.mapping, adj.st);
          if not isEmpty(new) then
            new := expand(new, full, vo, vn, eo, en, vars, eqns, kind);
          end if;
        then new;

        // default case
        case (FINAL(), FULL()) algorithm
          // 0. expand the integer matrix
          eqn_scalar_size := EquationPointers.scalarSize(eqns, true);
          adj.mapping := full.mapping;
          eo_lst := UnorderedMap.valueList(eo);
          en_lst := UnorderedMap.valueList(en);
          builder := IntMatrix.toBuilder(adj.m,
            estimateEntries(full.occurrences, adj.mapping, eo_lst, eqns) + estimateEntries(full.occurrences, adj.mapping, en_lst, eqns), true);


          // get the strictness ranking
          rank := Solvability.rank(Solvability.fromStrictness(getStrictness(adj)));
          // only merge if there is a second phase
          if not UnorderedMap.isEmpty(vn) and not UnorderedMap.isEmpty(en) then
            v := UnorderedMap.merge(v, vn, sourceInfo());
          end if;

          // I. update all old equations with the new variables
          if not UnorderedMap.isEmpty(vn) then
            for e in eo_lst loop
              filtered := Solvability.filter(UnorderedSet.toList(full.occurrences[e]), full.solvabilities[e], vn, 0, rank);
              upgradeRow(EquationPointers.getEqnAt(eqns, e), e, filtered, full.dependencies[e], full.repetitions[e], vn, vars.map, builder, adj.mapping, adj.modes);
            end for;
          end if;

          // II. update new equations with all variables
          if not UnorderedMap.isEmpty(en) then
            for e in en_lst loop
              filtered := Solvability.filter(UnorderedSet.toList(full.occurrences[e]), full.solvabilities[e], v, 0, rank);
              upgradeRow(EquationPointers.getEqnAt(eqns, e), e, filtered, full.dependencies[e], full.repetitions[e], v, vars.map, builder, adj.mapping, adj.modes);
            end for;
          end if;

          // transpose the matrix
          if UnorderedMap.isEmpty(vo) and UnorderedMap.isEmpty(vn) then
            max_index_var := 0;
          else
            max_index_var := intMax(max(i for i in UnorderedMap.valueList(vo)), max(i for i in UnorderedMap.valueList(vn)));
          end if;
          adj.m  := IntMatrix.fromBuilder(builder, eqn_scalar_size);
          adj.mT := IntMatrix.transpose(adj.m, VariablePointers.scalarSize(vars, true));
        then adj;

        // fail cases
        case (FINAL(), _) algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the full matrix expected to contain all information is instead of type "
            + strictnessString(getStrictness(full)) + "."});
        then fail();

        case (_, FULL()) algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the matrix to be expanded of type "
            + strictnessString(getStrictness(adj)) + " should be of type final."});
        then fail();

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " expected types final and full, got types " + strictnessString(getStrictness(adj))
            + " and " + strictnessString(getStrictness(full)) + "."});
        then fail();
      end match;

      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(toString(adj, "Expanded Final") + "\n");
      end if;
    end expand;

    function expandFull
      "usually only called from expand()"
      input output Matrix full                            "full matrix having all information";
      input UnorderedMap<ComponentRef, Integer> vo, vn    "old and new variable index map";
      input UnorderedMap<ComponentRef, Integer> eo, en    "old and new equation index map";
      input VariablePointers vars                         "all variables, containing new and old";
      input EquationPointers eqns                         "all equations, containing new and old";
      input Partition.Kind kind;
    algorithm
      full := match full
        local
          list<Pointer<Variable>> new_vars = list(VariablePointers.getVarAt(vars, idx) for idx in UnorderedMap.valueList(vn));
          list<Pointer<Equation>> new_eqns = list(EquationPointers.getEqnAt(eqns, idx) for idx in UnorderedMap.valueList(en));
          Integer index, size = EquationPointers.size(eqns);
          Pointer<Equation> eqn_ptr;
          UnorderedSet<ComponentRef> occ_set;
        case FULL() algorithm
          // 0. enlargen the arrays
          full := FULL(Array.expandToSize(size, full.equation_names, ComponentRef.EMPTY()),
            Array.expandToSize(size, full.occurrences, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual)),
            Array.expandToSize(size, full.dependencies, UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual)),
            Array.expandToSize(size, full.solvabilities, UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual)),
            Array.expandToSize(size, full.repetitions, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual)),
            Mapping.expand(full.mapping, new_eqns, new_vars));

          // I. update all old equations with the new variables
          if not UnorderedMap.isEmpty(vn) then
            for e in UnorderedMap.valueList(eo) loop
              eqn_ptr := EquationPointers.getEqnAt(eqns, e);
              index   := UnorderedMap.getSafe(Equation.getEqnName(eqn_ptr), eqns.map, sourceInfo());
              occ_set := collectDependenciesEquation(Pointer.access(eqn_ptr), kind, vn, full.dependencies[index], full.solvabilities[index], full.repetitions[index]);
              full.occurrences[index] := UnorderedSet.union(full.occurrences[index], occ_set);
            end for;
          end if;

          // II. update new equations with all variables
          if not UnorderedMap.isEmpty(en) then
            for e in UnorderedMap.valueList(en) loop
              eqn_ptr := EquationPointers.getEqnAt(eqns, e);
              index   := UnorderedMap.getSafe(Equation.getEqnName(eqn_ptr), eqns.map, sourceInfo());
              occ_set := collectDependenciesEquation(Pointer.access(eqn_ptr), kind, vars.map, full.dependencies[index], full.solvabilities[index], full.repetitions[index]);
              full.equation_names[index] := Equation.getEqnName(eqn_ptr);
              full.occurrences[index] := occ_set;
            end for;
          end if;
        then full;

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " expected type full, got type " + strictnessString(getStrictness(full)) + "."});
        then fail();
      end match;

      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(toString(full, "Expanded Full") + "\n");
      end if;
    end expandFull;

    function containsLoopCref
      "true if the expression contains a cref of the set, also as an element of an array in the set"
      input Expression exp;
      input UnorderedSet<ComponentRef> set;
      output Boolean b = Expression.fold(exp, function isLoopCref(set = set), false);
    end containsLoopCref;

    function isLoopCref
      input Expression exp;
      input output Boolean b;
      input UnorderedSet<ComponentRef> set;
    algorithm
      b := match (b, exp)
        case (false, Expression.CREF())
          then UnorderedSet.contains(exp.cref, set) or UnorderedSet.contains(ComponentRef.stripSubscriptsAll(exp.cref), set);
        else b;
      end match;
    end isLoopCref;

    function refine
      "refines the solvability kind using differentiation
      Note: only updates the solvabilites of the variables and equations from the maps v and e"
      input output Matrix full;
      input UnorderedMap<Path, Function> funcMap;
      input UnorderedMap<ComponentRef, Integer> v    "variables to refine";
      input UnorderedMap<ComponentRef, Integer> e    "equations to refine";
      input VariablePointers vars                    "all variables";
      input EquationPointers eqns                    "all equations";
      input UnorderedSet<ComponentRef> vars_set      "context variables to determine solvability";
      input Boolean init                             "true if initial";
    algorithm
      full := match full
        local
          DifferentiationArguments diffArgs = DifferentiationArguments.default(NBDifferentiate.DifferentiationType.SIMPLE, funcMap);
          Pointer<Equation> eqn_ptr;
          Expression residual = Expression.EMPTY(Type.REAL()), exp;
          Solve.Status status;
          Solvability sol;
          UnorderedSet<ComponentRef> linear_set, param_set, var_set;
          Boolean eqnIsDiscrete, eqnIsIf, eqnHasNoResidual;
          Option<Expression> residual_opt, coeff;

        case FULL() algorithm
          for eqn_idx in UnorderedMap.valueArray(e) loop
            eqn_ptr := EquationPointers.getEqnAt(eqns, eqn_idx);
            // ALGORITHM equations have no simple scalar residual for getResidualExp --
            // treat them like discrete equations (solveSimple fallback below) instead of
            // crashing, now that NBTearing.mo's initialize can pass them in here.
            eqnIsDiscrete := Equation.isDiscrete(eqn_ptr) or Equation.isWhenEquation(eqn_ptr) or Equation.isAlgorithm(eqn_ptr);
            eqnIsIf := Equation.isIfEquation(eqn_ptr);
            eqnHasNoResidual := false;
            if not (eqnIsDiscrete or eqnIsIf) then
              // e.g. a RECORD_EQUATION whose type has no '+'/'-'/'0' operators (a plain
              // Medium ThermodynamicState, for example) can't have a residual built at
              // all -- fall back to IMPLICIT below instead of crashing.
              residual_opt := Equation.tryGetResidualExp(eqn_ptr);
              if isSome(residual_opt) then
                SOME(residual) := residual_opt;
              else
                eqnHasNoResidual := true;
              end if;
            end if;
            for var in UnorderedSet.toArray(full.occurrences[eqn_idx]) loop
              // only do something if var is to be refined
              if UnorderedMap.contains(var, v) then
                // only do something if it is not implicit or unsolvable)
                sol := UnorderedMap.getSafe(var, full.solvabilities[eqn_idx], sourceInfo());
                if Solvability.rank(sol) < Solvability.rank(Solvability.IMPLICIT()) then
                  // booleans or (todo: enumerations)
                  if eqnIsDiscrete or not BVariable.checkCref(var, function BVariable.isContinuous(staticAsContinuous = init), sourceInfo()) then
                    // if the equation or cref type is boolean, it can only be solved if its isolated in the LHS or RHS
                    // Use solveSimple for this and check if status is EXPLICIT
                    (_, status, _) := Solve.solveSimple(Pointer.access(eqn_ptr), var);
                    sol := if status == NBSolve.Status.EXPLICIT then Solvability.EXPLICIT_LINEAR(NONE(), NONE()) else Solvability.UNSOLVABLE();
                  elseif eqnIsIf or eqnHasNoResidual then
                    // TODO more thorough analysis
                    sol := Solvability.IMPLICIT();
                  else
                    (diffArgs, coeff) := Solvability.coefficient(residual, var, diffArgs, getInstanceName());
                    exp := Util.getOptionOrDefault(coeff, residual);
                    if isNone(coeff) then
                      sol := Solvability.IMPLICIT();
                    elseif Expression.isZero(exp) then
                      sol := Solvability.UNSOLVABLE();
                    elseif containsLoopCref(exp, vars_set) then
                      // nonlinear -> unique solution if does not contain the variable itself
                      // TODO: might still be unique in some cases, even if contains the variable, e.g. `exp(x)`
                      sol := Solvability.EXPLICIT_NONLINEAR(not Expression.containsCref(exp, var));
                    else
                      // linear -> find all contained crefs and split them by kind. remove constants and save params / variables
                      linear_set  := Expression.extractCrefs(exp);
                      linear_set  := UnorderedSet.filterOnFalse(linear_set, function BVariable.checkCref(func = BVariable.isConst, info = sourceInfo()));
                      (param_set, var_set) := UnorderedSet.splitOnTrue(linear_set, function BVariable.checkCref(func = BVariable.isParamOrConst, info = sourceInfo()));
                      sol := Solvability.EXPLICIT_LINEAR(
                        pars = if UnorderedSet.isEmpty(param_set) then NONE() else SOME(param_set),
                        vars = if UnorderedSet.isEmpty(var_set) then NONE() else SOME(var_set));
                      if Solvability.hasZeroElement(exp, eqn_ptr) then
                        sol := Solvability.IMPLICIT();
                      end if;
                    end if;
                  end if;
                  UnorderedMap.add(var, sol, full.solvabilities[eqn_idx]);
                end if;
              end if;
            end for;
          end for;
        then full;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " expected type full, got type " + strictnessString(getStrictness(full)) + "."});
        then fail();
      end match;

      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(toString(full, "Refined Full") + "\n");
      end if;
    end refine;

    function compress
      "use after equations have been removed"
      input output Matrix adj;
      input output Matrix full;
      input EquationPointers eqns;
      input VariablePointers vars;
      input UnorderedMap<ComponentRef, Integer> old_map;
    protected
      Integer index_old, index_new, size = EquationPointers.size(eqns);
      ComponentRef name;
      array<ComponentRef> equation_names;
      array<UnorderedSet<ComponentRef>> occurrences;
      array<UnorderedMap<ComponentRef, Dependency>> dependencies;
      array<UnorderedMap<ComponentRef, Solvability>> solvabilities;
      array<UnorderedSet<ComponentRef>> repetitions;
      Mapping mapping;
      IntMatrix m;
      array<Integer> m_data, m_aux;
      IntMatrix.CopyMap copy_map;
      Integer old_start, old_size, new_start, new_size;
    algorithm
      (adj, full) := match (adj, full)
        local
          Matrix new_adj, new_full;
        case (FINAL(), FULL()) algorithm
          // create the index mapping from scratch
          mapping := Mapping.create(eqns, vars);

          // create empty arrays for the structures
          m               := IntMatrix.new(arrayLength(mapping.eqn_StA));
          m_data          := IntMatrix.entries(adj.m);
          m_aux           := IntMatrix.payload(adj.m);
          copy_map        := IntMatrix.newCopyMap(adj.m);
          equation_names  := arrayCreate(size, ComponentRef.EMPTY());
          occurrences      := arrayCreate(size, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
          dependencies    := arrayCreate(size, UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual));
          solvabilities   := arrayCreate(size, UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual));
          repetitions     := arrayCreate(size, UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
          // loop over each equation and copy the corresponding maps and sets
          for eqn_ptr in EquationPointers.toList(eqns) loop
            name        := Equation.getEqnName(eqn_ptr);
            index_new   := UnorderedMap.getSafe(name, eqns.map, sourceInfo());
            index_old   := UnorderedMap.getSafe(name, old_map, sourceInfo());
            // create structures for final matrix
            (old_start, old_size)     := adj.mapping.eqn_AtS[index_old];
            (new_start, new_size)     := mapping.eqn_AtS[index_new];
            if old_size == new_size then
              for i in 0:old_size-1 loop
                IntMatrix.copyRow(adj.m, old_start+i, m_data, m_aux, m, new_start+i, copy_map);
              end for;
            else
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " sizes (old: " + intString(old_size) + ", new: "
                + intString(new_size) + " do not mach for equation:\n" + Equation.pointerToString(eqn_ptr)});
              fail();
            end if;
            // create the structures for full matrix
            equation_names[index_new] := name;
            occurrences[index_new]     := full.occurrences[index_old];
            dependencies[index_new]   := full.dependencies[index_old];
            solvabilities[index_new]  := full.solvabilities[index_old];
            repetitions[index_new]    := full.repetitions[index_old];
          end for;

          new_adj  := FINAL(m, IntMatrix.transpose(m, VariablePointers.scalarSize(vars, true)), mapping, adj.modes, adj.st);
          new_full := FULL(equation_names, occurrences, dependencies, solvabilities, repetitions, mapping);
        then (new_adj, new_full);

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " expected types final and full, got types " + strictnessString(getStrictness(adj))
            + " and " + strictnessString(getStrictness(full)) + "."});
        then fail();
      end match;

      if Flags.isSet(Flags.BLT_MATRIX_DUMP) then
        print(toString(adj, "Compressed Final") + "\n");
        print(toString(full, "Compressed Full") + "\n");
      end if;
    end compress;

    function combine
      "for now only combines sparsity matrices as its the only one needed"
      input list<Matrix> matrices;
      output Matrix result;
    protected
      list<list<ComponentRef>> equation_names = {};
      list<list<Iterator>> equation_iterators = {};
      list<list<UnorderedMap<ComponentRef, Dependency>>> dependencies = {};
      list<list<UnorderedSet<ComponentRef>>> repetitions = {};
      list<list<list<ComponentRef>>> solved_crefs = {};
      list<list<LoopMembers>> loops = {};
    algorithm
      for matrix in listReverse(matrices) loop
        _ := match matrix
          case SPARSITY() algorithm
            equation_names      := arrayList(matrix.equation_names) :: equation_names;
            equation_iterators  := arrayList(matrix.equation_iterators) :: equation_iterators;
            dependencies        := arrayList(matrix.dependencies) :: dependencies;
            repetitions         := arrayList(matrix.repetitions) :: repetitions;
            solved_crefs        := arrayList(matrix.solved_crefs) :: solved_crefs;
            loops               := matrix.loops :: loops;
          then ();

          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " expected type sparsity, got type " + strictnessString(getStrictness(matrix)) + "."});
          then fail();
        end match;
      end for;

      // compile the final result
      result := SPARSITY(
        equation_names      = listArray(List.flatten(equation_names)),
        equation_iterators  = listArray(List.flatten(equation_iterators)),
        dependencies        = listArray(List.flatten(dependencies)),
        repetitions         = listArray(List.flatten(repetitions)),
        solved_crefs        = listArray(List.flatten(solved_crefs)),
        loops               = List.flatten(loops)
      );
    end combine;

    function toString
      input Matrix adj;
      input output String str = "";
    algorithm
      str := match adj
        local
          list<Type> types;
          array<String> solved, names, types_str, complex_sizes;
          Integer length0, length1, length2, length3;

        case FULL() algorithm
          str := StringUtil.headline_2(str + "FULL Adjacency Matrix") + "\n";
          types := list(ComponentRef.getSubscriptedType(name) for name in adj.equation_names);
          complex_sizes := listArray(list(Util.applyOptionOrDefault(Type.complexSize(ty, true), intString, "0") for ty in types));
          types_str := listArray(list(dimsString(Type.arrayDims(ty)) for ty in types));
          names := listArray(list(ComponentRef.toString(name) for name in adj.equation_names));
          length0 := max(stringLength(sz) for sz in complex_sizes);
          length1 := max(stringLength(ty) for ty in types_str) + 1;
          length2 := max(stringLength(name) for name in names) + 3;
          for i in 1:arrayLength(names) loop
            str := str
              + arrayGet(complex_sizes, i) + " " + StringUtil.repeat(" ", length0 - stringLength(arrayGet(complex_sizes, i))) + " | "
              + arrayGet(types_str, i) + " " + StringUtil.repeat(".", length1 - stringLength(arrayGet(types_str, i)))
              + arrayGet(names, i) + " " + StringUtil.repeat(".", length2 - stringLength(arrayGet(names, i)))
              + " " + List.toString(UnorderedSet.toList(adj.occurrences[i]), function fullString(dep_map = adj.dependencies[i],
              sol_map = adj.solvabilities[i], rep_set = adj.repetitions[i])) + "\n";
          end for;
        then str;

        case FINAL() algorithm
          str := StringUtil.headline_2(str + "FINAL Adjacency Matrix") + "\n";
          if IntMatrix.rows(adj.m) > 0 then
            str := str + StringUtil.headline_4("Normal Adjacency Matrix (row = equation)");
            str := str + IntMatrix.toString(adj.m);
          end if;
          str := str + "\n";
          if IntMatrix.rows(adj.mT) > 0 then
            str := str + StringUtil.headline_4("Transposed Adjacency Matrix (row = variable)");
            str := str + IntMatrix.toString(adj.mT);
          end if;
          str := str + "\n" + Mapping.toString(adj.mapping);
        then str;

        case SPARSITY() algorithm
          str := StringUtil.headline_2(str + "SPARSITY Adjacency Matrix") + "\n";
          types := list(ComponentRef.getSubscriptedType(name) for name in adj.equation_names);
          complex_sizes := listArray(list(Util.applyOptionOrDefault(Type.complexSize(ty, true), intString, "0") for ty in types));
          types_str := listArray(list(dimsString(Type.arrayDims(ty)) for ty in types));
          names := listArray(list(ComponentRef.toString(name) for name in adj.equation_names));
          solved := listArray(list(List.toString(var_list, ComponentRef.toString) for var_list in adj.solved_crefs));
          length0 := max(stringLength(sz) for sz in complex_sizes);
          length1 := max(stringLength(ty) for ty in types_str) + 1;
          length2 := max(stringLength(name) for name in names) + 3;
          length3 := max(stringLength(var) for var in solved) + 3;
          for i in 1:arrayLength(names) loop
            str := str
              + arrayGet(complex_sizes, i) + " " + StringUtil.repeat(" ", length0 - stringLength(arrayGet(complex_sizes, i))) + " | "
              + arrayGet(types_str, i) + " " + StringUtil.repeat(".", length1 - stringLength(arrayGet(types_str, i)))
              + arrayGet(names, i) + " " + StringUtil.repeat(".", length2 - stringLength(arrayGet(names, i)))
              + arrayGet(solved, i) + " " + StringUtil.repeat(".", length3 - stringLength(arrayGet(solved, i)))
              + " " + List.toString(UnorderedMap.keyList(adj.dependencies[i]), function sparsityString(dep_map = adj.dependencies[i],
              rep_set = adj.repetitions[i])) + "\n";
          end for;
        then str;

        case EMPTY() then str + StringUtil.headline_4("EMPTY Adjacency Matrix") + "\n";
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of unknown adjacency matrix type."});
        then fail();
      end match;
    end toString;

    function solvabilityString
      input Matrix adj;
      input output String str = "";
    algorithm
      str := match adj
        local
          list<ComponentRef> XX, II, NM, NP, LV, LP, LC, QQ;
          list<String> xx = {}, ii = {}, nm = {}, np = {}, lv = {}, lp = {}, lc = {}, qq = {};
          array<String> names, types, XX_, II_, NM_, NP_, LV_, LP_, LC_, QQ_;
          Integer length1, length2, length_xx, length_ii, length_nm, length_np, length_lv, length_lp, length_lc, length_qq;

        case FULL() algorithm
          str := StringUtil.headline_2(str + " Solvability Adjacency Matrix") + "\n";
          types := listArray(list(intString(Type.sizeOf(ComponentRef.getSubscriptedType(name), true)) for name in adj.equation_names));
          names := listArray(list(ComponentRef.toString(name) for name in adj.equation_names));
          for i in arrayLength(names):-1:1 loop
            (XX, II, NM, NP, LV, LP, LC, QQ) := Solvability.categorize(UnorderedSet.toList(adj.occurrences[i]), adj.solvabilities[i]);
            xx := List.toStringCustom(XX, ComponentRef.toString, "XX ", "{", ",", "}", false) :: xx;
            ii := List.toStringCustom(II, ComponentRef.toString, "II ", "{", ",", "}", false) :: ii;
            nm := List.toStringCustom(NM, ComponentRef.toString, "N- ", "{", ",", "}", false) :: nm;
            np := List.toStringCustom(NP, ComponentRef.toString, "N+ ", "{", ",", "}", false) :: np;
            lv := List.toStringCustom(LV, ComponentRef.toString, "LV ", "{", ",", "}", false) :: lv;
            lp := List.toStringCustom(LP, ComponentRef.toString, "LP ", "{", ",", "}", false) :: lp;
            lc := List.toStringCustom(LC, ComponentRef.toString, "LC ", "{", ",", "}", false) :: lc;
            qq := List.toStringCustom(QQ, ComponentRef.toString, "|| ", "{", ",", "}", false) :: qq;
          end for;
          XX_ := listArray(xx);
          II_ := listArray(ii);
          NM_ := listArray(nm);
          NP_ := listArray(np);
          LV_ := listArray(lv);
          LP_ := listArray(lp);
          LC_ := listArray(lc);
          QQ_ := listArray(qq);
          length1 := max(stringLength(ty) for ty in types) + 1;
          length2 := max(stringLength(name) for name in names) + 3;
          length_xx := max(stringLength(s) for s in XX_);
          length_ii := max(stringLength(s) for s in II_);
          length_nm := max(stringLength(s) for s in NM_);
          length_np := max(stringLength(s) for s in NP_);
          length_lv := max(stringLength(s) for s in LV_);
          length_lp := max(stringLength(s) for s in LP_);
          length_lc := max(stringLength(s) for s in LC_);
          length_qq := max(stringLength(s) for s in QQ_);
          for i in 1:arrayLength(names) loop
            str := str + arrayGet(types, i) + " " + StringUtil.repeat(".", length1 - stringLength(arrayGet(types, i))) + " "
              + arrayGet(names, i) + " " + StringUtil.repeat(".", length2 - stringLength(arrayGet(names, i)))
              + arrayGet(LC_, i) + " " + StringUtil.repeat(".", length_lc - stringLength(arrayGet(LC_, i)))
              + arrayGet(LP_, i) + " " + StringUtil.repeat(".", length_lp - stringLength(arrayGet(LP_, i)))
              + arrayGet(LV_, i) + " " + StringUtil.repeat(".", length_lv - stringLength(arrayGet(LV_, i)))
              + arrayGet(NP_, i) + " " + StringUtil.repeat(".", length_np - stringLength(arrayGet(NP_, i)))
              + arrayGet(NM_, i) + " " + StringUtil.repeat(".", length_nm - stringLength(arrayGet(NM_, i)))
              + arrayGet(II_, i) + " " + StringUtil.repeat(".", length_ii - stringLength(arrayGet(II_, i)))
              + arrayGet(XX_, i) + " " + StringUtil.repeat(".", length_xx - stringLength(arrayGet(XX_, i)))
              + arrayGet(QQ_, i) + " " + StringUtil.repeat(".", length_qq - stringLength(arrayGet(QQ_, i))) + "\n";
          end for;
        then str;
        else toString(adj, str);
      end match;
    end solvabilityString;

    function dependencyString
      input Matrix adj;
      input output String str = "";
    algorithm
      str := match adj
        local
          list<ComponentRef> F, R, E, A, S, K;
          list<String> f = {}, r = {}, e = {}, a = {}, s = {}, k = {};
          array<String> names, types, F_, R_, E_, A_, S_, K_;
          Integer length1, length2, lengthf, lengthr, lengthe, lengtha, lengths, lengthk;

        case FULL() algorithm
          str := StringUtil.headline_2(str + " Dependency Adjacency Matrix") + "\n";
          types := listArray(list(intString(Type.sizeOf(ComponentRef.getSubscriptedType(name), true)) for name in adj.equation_names));
          names := listArray(list(ComponentRef.toString(name) for name in adj.equation_names));
          for i in arrayLength(names):-1:1 loop
            (F, R, E, A, S, K) := Dependency.categorize(UnorderedSet.toList(adj.occurrences[i]), adj.dependencies[i], adj.repetitions[i]);
            f := List.toStringCustom(F, ComponentRef.toString, "[!]", "{", ",", "}", false) :: f;
            r := List.toStringCustom(R, ComponentRef.toString, "[-]", "{", ",", "}", false) :: r;
            e := List.toStringCustom(E, ComponentRef.toString, "[+]", "{", ",", "}", false) :: e;
            a := List.toStringCustom(A, ComponentRef.toString, "[:]", "{", ",", "}", false) :: a;
            s := List.toStringCustom(S, ComponentRef.toString, "[.]", "{", ",", "}", false) :: s;
            k := List.toStringCustom(K, ComponentRef.toString, "[o]", "{", ",", "}", false) :: k;
          end for;
          F_ := listArray(f);
          R_ := listArray(r);
          E_ := listArray(e);
          A_ := listArray(a);
          S_ := listArray(s);
          K_ := listArray(k);
          length1 := max(stringLength(ty) for ty in types) + 1;
          length2 := max(stringLength(name) for name in names) + 3;
          lengthf := max(stringLength(st) for st in F_);
          lengthr := max(stringLength(st) for st in R_);
          lengthe := max(stringLength(st) for st in E_);
          lengtha := max(stringLength(st) for st in A_);
          lengths := max(stringLength(st) for st in S_);
          lengthk := max(stringLength(st) for st in K_);
          for i in 1:arrayLength(names) loop
            str := str + arrayGet(types, i) + " " + StringUtil.repeat(".", length1 - stringLength(arrayGet(types, i))) + " "
              + arrayGet(names, i) + " " + StringUtil.repeat(".", length2 - stringLength(arrayGet(names, i)))
              + arrayGet(K_, i) + " " + StringUtil.repeat(".", lengthk - stringLength(arrayGet(K_, i)))
              + arrayGet(S_, i) + " " + StringUtil.repeat(".", lengths - stringLength(arrayGet(S_, i)))
              + arrayGet(A_, i) + " " + StringUtil.repeat(".", lengtha - stringLength(arrayGet(A_, i)))
              + arrayGet(E_, i) + " " + StringUtil.repeat(".", lengthe - stringLength(arrayGet(E_, i)))
              + arrayGet(R_, i) + " " + StringUtil.repeat(".", lengthr - stringLength(arrayGet(R_, i)))
              + arrayGet(F_, i) + " " + StringUtil.repeat(".", lengthf - stringLength(arrayGet(F_, i))) + "\n";
          end for;
        then str;
        else toString(adj, str);
      end match;
    end dependencyString;

    function getStrictness
      input Matrix adj;
      output MatrixStrictness st;
    algorithm
      st := match adj
        case FULL() then MatrixStrictness.FULL;
        case FINAL() then adj.st;
        case EMPTY() then adj.st;
        else fail();
      end match;
    end getStrictness;

    function isEmpty
      input Matrix adj;
      output Boolean b;
    algorithm
      b := match adj
        case EMPTY() then true;
        else              false;
      end match;
    end isEmpty;

    function getMappingOpt
      input Matrix adj;
      output Option<Mapping> mapping;
    algorithm
      mapping := match adj
        case FULL()  then SOME(adj.mapping);
        case FINAL() then SOME(adj.mapping);
        else NONE();
      end match;
    end getMappingOpt;

    function nonZeroCount
      input Matrix adj;
      output Integer count;
    algorithm
      count := match adj
        case FINAL()  then IntMatrix.nonZeroCount(adj.m);
        case EMPTY()         then 0;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of unknown matrix type."});
        then fail();
      end match;
    end nonZeroCount;

  protected
    function fullString
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, Dependency> dep_map;
      input UnorderedMap<ComponentRef, Solvability> sol_map;
      input UnorderedSet<ComponentRef> rep_set;
      output String str = ComponentRef.toString(cref) + "[";
    algorithm
      str := str + Solvability.toString(UnorderedMap.getSafe(cref, sol_map, sourceInfo()))
        + "|" + Dependency.toString(UnorderedMap.getSafe(cref, dep_map, sourceInfo()));
      if UnorderedSet.contains(cref, rep_set) then str := str + "+"; end if;
      str := str + "]";
    end fullString;

    function sparsityString
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, Dependency> dep_map;
      input UnorderedSet<ComponentRef> rep_set;
      output String str = ComponentRef.toString(cref) + "[";
    algorithm
      str := str + Dependency.toString(UnorderedMap.getSafe(cref, dep_map, sourceInfo()));
      if UnorderedSet.contains(cref, rep_set) then str := str + "+"; end if;
      str := str + "]";
    end sparsityString;

    function dimsString
      input list<Dimension> dims;
      output String str;
    algorithm
      str := match dims
        case {} then "{1}";
        else List.toString(list(Dimension.size(d, true) for d in dims), intString);
      end match;
    end dimsString;

    function initialize
      input Mapping mapping;
      input MatrixStrictness st;
      output Matrix adj;
    protected
      Integer eqn_scalar_size, var_scalar_size;
    algorithm
      eqn_scalar_size := arrayLength(mapping.eqn_StA);
      var_scalar_size := arrayLength(mapping.var_StA);
      if eqn_scalar_size > 0 or var_scalar_size > 0 then
        adj := FINAL(IntMatrix.new(eqn_scalar_size), IntMatrix.new(var_scalar_size), mapping, Modes.new(), st);
      else
        adj := EMPTY(st);
      end if;
    end initialize;

    function estimateEntries
      "estimates how many entries the given equations contribute, to size the builder.
      equations with full dependency (see upgradeRow) add one shared section instead."
      input array<UnorderedSet<ComponentRef>> occ;
      input Mapping mapping;
      input list<Integer> indices;
      input EquationPointers eqns;
      output Integer n = 0;
    protected
      Integer sz;
      Pointer<Equation> eqn_ptr;
    algorithm
      for i in indices loop
        eqn_ptr := EquationPointers.getEqnAt(eqns, i);
        if not isFullDependency(eqn_ptr) then
          (_, sz) := mapping.eqn_AtS[i];
          n := n + UnorderedSet.size(occ[i]) * sz;
        end if;
      end for;
    end estimateEntries;

    function isFullDependency
      "every scalar row of the equation depends on all its variables (algorithms, if-equations,
       when-equations with several assignments)"
      input Pointer<Equation> eqn_ptr;
      output Boolean b = Equation.isAlgorithm(eqn_ptr) or Equation.isIfEquation(eqn_ptr) or Equation.isGroupedWhen(eqn_ptr);
    end isFullDependency;

    function upgradeRow
      input Pointer<Equation> eqn_ptr;
      input Integer eqn_arr_idx;
      input list<ComponentRef> dependencies             "dependent var crefs";
      input UnorderedMap<ComponentRef, Dependency> dep  "dependency map";
      input UnorderedSet<ComponentRef> rep              "repetition set";
      input UnorderedMap<ComponentRef, Integer> map     "unordered map to check for relevance";
      input UnorderedMap<ComponentRef, Integer> fullmap "unordered map to check for general relevance";
      input IntMatrix.Builder m;
      input Mapping mapping;
      input ModeTable modes;
      input Iterator iter_ = Iterator.EMPTY();
    protected
      Integer eqn_scal_idx, eqn_size, section;
      list<Integer> row;
      Equation eqn = Pointer.access(eqn_ptr);
      Iterator iter = Equation.getForIterator(eqn);
      Type ty = Equation.getType(eqn, true);
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
    algorithm
      try
        // don't do this for if equations as soon as we properly split them
        if isFullDependency(eqn_ptr) then
          // algorithm full dependency: all scalar rows share one section
          (eqn_scal_idx, eqn_size) := mapping.eqn_AtS[eqn_arr_idx];
          row := Slice.upgradeRowFull(dependencies, map, mapping);
          if not listEmpty(row) then
            section := IntMatrix.builderSection(m, row);
            for i in 0:eqn_size-1 loop
              IntMatrix.builderAddSection(m, eqn_scal_idx+i, section);
            end for;
          end if;
        else
          // todo: if, when single equation (needs to be updated for if)

          // add the optional surrounding iterator frames
          if not Iterator.isEmpty(iter_) then
            (names, ranges, maps) := Iterator.getFrames(iter_);
            iter := Iterator.addFrames(iter, List.zip3(names, ranges, maps));
          end if;

          Slice.upgradeRow(Equation.getEqnName(eqn_ptr), eqn_arr_idx, iter, ty, dependencies, dep, rep, map, fullmap, m, mapping, modes);
        end if;
      else
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + Equation.pointerToString(eqn_ptr)});
        fail();
      end try;
    end upgradeRow;

  end Matrix;

  uniontype Dependency
    "the dependency kind to show how a component reference occurs in an equation.
    for each dimension there has to be one dependency kind."
    type Kind = enumeration(REGULAR, REDUCTION);

    record DEPENDENCY
      array<list<Integer>> skips;
      list<Dependency.Kind> kinds;
    end DEPENDENCY;

    function join
      "the dependency of a variable that occurs as dep and as opt_dep, a dimension is
      a reduction if it is one in either"
      input output Dependency dep;
      input Option<Dependency> opt_dep;
    algorithm
      dep := match opt_dep
        local
          Dependency dep2;
        case SOME(dep2) guard listLength(dep.kinds) == listLength(dep2.kinds) algorithm
          dep.kinds := List.threadMap(dep.kinds, dep2.kinds, function joinKind());
        then dep;
        else dep;
      end match;
    end join;

    function joinKind
      input Kind kind1;
      input Kind kind2;
      output Kind kind = if kind1 == Kind.REDUCTION or kind2 == Kind.REDUCTION then Kind.REDUCTION else Kind.REGULAR;
    end joinKind;

    function toString
      input Dependency dep;
      output String str;
    protected
      function kindString
        input Kind kind;
        output String str;
      algorithm
        str := match kind
          case Kind.REGULAR then ":";
                            else "-";
        end match;
      end kindString;
      String str1, str2;
    algorithm
      str1 := Array.toString(dep.skips, function List.toString(
        inPrintFunc = intString, style = List.Style.FLAT_CURLY), "", "", ", ", "");
      str2 := List.toString(dep.kinds, kindString, List.Style.FLAT);
      str := if str1 == "" or str2 == "" then str1 + str2 else str1 + ", " + str2;
      str := "{" + str + "}";
    end toString;

    function toBoolean
      "converts the regular/reduction part of the dependency to a boolean list for scalarization"
      input Dependency dep;
      output list<Boolean> b = list(not isReductionKind(k) for k in dep.kinds);
    end toBoolean;

    function create
      input Type sub_ty;
      input Integer depth;
      output Dependency dep;
    algorithm
      dep := DEPENDENCY(arrayCreate(depth, {}), list(Kind.REGULAR for dim guard(not Dimension.isOne(dim)) in Type.arrayDims(sub_ty)));
    end create;

    function update
      "sets the dependency of num dimensions
      REGULAR -> REDUCTION"
      input ComponentRef cref;
      input Integer num     "number of dependencies to turn to reductions. negative means all";
      input Boolean reverse "true = from right, false = from left";
      input UnorderedMap<ComponentRef, Dependency> map;
    protected
      Option<Dependency> opt_dep = UnorderedMap.get(cref, map);
      Dependency dep;
      list<Kind> kinds;
      Integer res;

      function makeNewKinds
        input output list<Kind> kinds;
        input output Integer num;
      algorithm
        (kinds, num) := match (kinds, num)
          local
            list<Kind> rest;
          case (_, 0) then (kinds, num);
          case (_::rest, _) algorithm
            (kinds, num) := makeNewKinds(rest, num-1);
          then (Kind.REDUCTION :: kinds, num);
          else (kinds, num);
        end match;
      end makeNewKinds;
    algorithm
      if isSome(opt_dep) then
        SOME(dep) := opt_dep;

        // turn to reductions
        if reverse then
          (kinds, res) := makeNewKinds(listReverse(dep.kinds), num);
          dep.kinds := listReverse(kinds);
        else
          (kinds, res) := makeNewKinds(dep.kinds, num);
          dep.kinds := kinds;
        end if;

        // if any remain, remove from skips
        if res > 0 then
          removeSkips(cref, map, res, reverse);
        end if;

        // add the updated dependency back to the map
        UnorderedMap.add(cref, dep, map);
      else
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because cref "
         + ComponentRef.toString(cref) + " was not found in the map."});
        fail();
      end if;
    end update;

    function skip
      input ComponentRef cref;
      input Integer depth;
      input Integer sk;
      input UnorderedMap<ComponentRef, Dependency> map;
    protected
      Option<Dependency> opt_dep = UnorderedMap.get(cref, map);
      Dependency dep;
    algorithm
      if isSome(opt_dep) then
        SOME(dep) := opt_dep;
        if arrayLength(dep.skips) >= depth then
          // this might scale badly, try to unique the lists in the end or always use sets here
          arrayUpdate(dep.skips, depth, UnorderedSet.unique_list(sk :: dep.skips[depth], Util.id, intEq));
        else
          if Flags.isSet(Flags.FAILTRACE) then
            Error.addCompilerWarning(getInstanceName() + ": Cref " + ComponentRef.toString(cref)
            + " was saved with depth " + intString(arrayLength(dep.skips)) + " but depth " + intString(depth) + " was requested.");
          end if;
        end if;

        UnorderedMap.add(cref, dep, map);
      else
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because cref "
         + ComponentRef.toString(cref) + " was not found in the map."});
        fail();
      end if;
    end skip;

    function removeSkips
      input ComponentRef cref;
      input UnorderedMap<ComponentRef, Dependency> map;
      input Integer num = -1        "number of skips to remove. negative implys all";
      input Boolean reverse = false "if num > 0 this removes true->from right, false->from left";
    protected
      Option<Dependency> opt_dep = UnorderedMap.get(cref, map);
      Dependency dep;
      Integer rest = num;
      Integer i, len;
    algorithm
      if isSome(opt_dep) then
        SOME(dep) := opt_dep;
        if num < 0 then
          // remove all skips
          for i in 1:arrayLength(dep.skips) loop
            arrayUpdate(dep.skips, i, {});
          end for;
        else
          // remove specific number
          i := if reverse then arrayLength(dep.skips) else 1;
          while rest > 0 and i > 0 and i < arrayLength(dep.skips)+1 loop
            len := listLength(dep.skips[i]);
            if len <= rest then
              // can remove full list
              arrayUpdate(dep.skips, i, {});
            elseif len > 0 then
              // list needs to be reduced
              if reverse then
                arrayUpdate(dep.skips, i, List.firstN(dep.skips[i], len - rest));
              else
                arrayUpdate(dep.skips, i, List.lastN(dep.skips[i], len - rest));
              end if;
            end if;
            // update rest to remove and move iterator
            rest := rest - len;
            i := if reverse then i - 1 else i + 1;
          end while;
        end if;
        UnorderedMap.add(cref, dep, map);
      else
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because cref "
         + ComponentRef.toString(cref) + " was not found in the map."});
        fail();
      end if;
    end removeSkips;

    function updateList
      input list<ComponentRef> lst;
      input Integer num;
      input Boolean reverse;
      input UnorderedMap<ComponentRef, Dependency> map;
    algorithm
      for cref in lst loop
        update(cref, num, reverse, map);
      end for;
    end updateList;

    function skipList
      input list<ComponentRef> lst;
      input Integer depth;
      input Integer sk;
      input UnorderedMap<ComponentRef, Dependency> map;
    algorithm
      for cref in lst loop
        skip(cref, depth, sk, map);
      end for;
    end skipList;

    function removeSkipsList
      input list<ComponentRef> lst;
      input UnorderedMap<ComponentRef, Dependency> map;
    algorithm
      for cref in lst loop
        removeSkips(cref, map);
      end for;
    end removeSkipsList;

    function addListFull
      "adds a list and applies full dependency"
      input list<ComponentRef> lst;
      input Integer depth;
      input UnorderedMap<ComponentRef, Dependency> map;
      input UnorderedSet<ComponentRef> rep;
    protected
      Dependency dep;
    algorithm
      for cref in lst loop
        UnorderedMap.add(cref, create(ComponentRef.getSubscriptedType(cref), depth), map);
        UnorderedSet.add(cref, rep);
      end for;
      updateList(lst, -1, false, map);
    end addListFull;

    function isReductionKind
      input Dependency.Kind kind;
      output Boolean b = kind == Kind.REDUCTION;
    end isReductionKind;

    function categorize
      input list<ComponentRef> crefs;
      input UnorderedMap<ComponentRef, Dependency> map;
      input UnorderedSet<ComponentRef> rep_set;
      output list<ComponentRef> F = {};
      output list<ComponentRef> R = {};
      output list<ComponentRef> E = {};
      output list<ComponentRef> A = {};
      output list<ComponentRef> S = {};
      output list<ComponentRef> K = {};
    protected
      Boolean repeats;
    algorithm
      for cref in crefs loop
        repeats := UnorderedSet.contains(cref, rep_set);
        _ := match UnorderedMap.getSafe(cref, map, sourceInfo())
          local
            array<list<Integer>> skips;
            list<Kind> kinds;
          case DEPENDENCY(skips = skips) guard(not Array.all(skips, listEmpty))
            algorithm K := cref :: K; then ();
          case DEPENDENCY(kinds = {}) guard(repeats)
            algorithm E := cref :: E; then ();
          case DEPENDENCY(kinds = {})
            algorithm S := cref :: S; then ();
          case DEPENDENCY(kinds = kinds) algorithm
            if List.any(kinds, isReductionKind) then
              if repeats then
                F := cref :: F;
              else
                R := cref :: R;
              end if;
            else
              A := cref :: A;
            end if;
          then ();
          else ();
        end match;
      end for;
    end categorize;

    function convert
      input Dependency dep;
      output OldSimCode.Dependency odep;
    protected
      function convertKind
        input Kind kind;
        output Boolean okind = kind == Kind.REDUCTION;
      end convertKind;
    algorithm
      odep := OldSimCode.DEPENDENCY(dep.skips, list(convertKind(kind) for kind in dep.kinds));
    end convert;
  end Dependency;

  uniontype Solvability
    record UNKNOWN end UNKNOWN; // do not set, only used as default if unset
    record UNSOLVABLE end UNSOLVABLE;
    record NO_DERIVATIVE "unsolvable and only in noDerivative inputs of functions" end NO_DERIVATIVE;
    record IMPLICIT end IMPLICIT;

    record EXPLICIT_NONLINEAR
      Boolean unique "true if it has a unique solution when solved";
    end EXPLICIT_NONLINEAR;

    record EXPLICIT_LINEAR
      Option<UnorderedSet<ComponentRef>> pars "parameters we need to divide by to solve";
      Option<UnorderedSet<ComponentRef>> vars "variables we need to divide by to solve";
    end EXPLICIT_LINEAR;

    function toString
      input Solvability sol;
      output String str;
    algorithm
      str := match sol
        case UNSOLVABLE()         then "XX";
        case NO_DERIVATIVE()      then "XD";
        case IMPLICIT()           then "II";
        case EXPLICIT_NONLINEAR() then "N" + (if sol.unique then "+" else "-");
        case EXPLICIT_LINEAR()    then "L" + (if isSome(sol.vars) then "V" elseif isSome(sol.pars) then "P" else "C");
        case UNKNOWN()            then "||";
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of unknown solvability kind."});
        then fail();
      end match;
    end toString;

    function rank
      input Solvability sol;
      output Integer r;
    algorithm
      r := match sol
        case NO_DERIVATIVE()                      then 8;
        case UNSOLVABLE()                         then 7;
        case IMPLICIT()                           then 6;
        case EXPLICIT_NONLINEAR(unique = false)   then 5;
        case EXPLICIT_NONLINEAR()                 then 4;
        case EXPLICIT_LINEAR(vars = SOME(_))      then 3;
        case EXPLICIT_LINEAR(pars = SOME(_))      then 2;
        case EXPLICIT_LINEAR()                    then 1;
        case UNKNOWN()                            then 0;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of unknown solvability kind."});
        then fail();
      end match;
    end rank;

    function update
      "sets the solvability of a component reference if it is of
      higher rank than previously determined"
      input ComponentRef cref;
      input Solvability sol;
      input UnorderedMap<ComponentRef, Solvability> map;
    algorithm
      if rank(sol) > rank(Util.getOptionOrDefault(UnorderedMap.get(cref, map), UNKNOWN())) then
        UnorderedMap.add(cref, sol, map);
      end if;
    end update;

    function hasZeroElement
      "true if the coefficient of a for-equation is zero for one of its iterations, e.g. {0.0, 1.0}[i]"
      input Expression coeff;
      input Pointer<Equation> eqn_ptr;
      output Boolean b = false;
    algorithm
      if not Equation.isForEquation(eqn_ptr) or Expression.isLiteral(coeff) then return; end if;
      b := match iterationCoefficients(coeff, eqn_ptr)
        local
          Expression exp;
        case SOME(exp) then List.any(Expression.arrayScalarElements(exp), Expression.isZero);
        else false;
      end match;
    end hasZeroElement;

    function iterationCoefficients
      "the coefficient with parameter bindings, for a for-equation evaluated for all iterations.
      NONE() if it cannot be evaluated to a literal."
      input Expression coeff;
      input Pointer<Equation> eqn_ptr;
      output Option<Expression> values = NONE();
    protected
      list<ComponentRef> names;
      list<Expression> ranges;
      list<Option<Iterator>> maps;
      Expression exp;
      Type ty;
    algorithm
      exp := evaluateCoefficient(coeff);
      if Expression.isLiteral(exp) then
        values := SOME(exp);
        return;
      end if;
      if not Equation.isForEquation(eqn_ptr) then return; end if;
      (names, ranges, maps) := Iterator.getFrames(Equation.getForIterator(Pointer.access(eqn_ptr)));
      if not (List.all(ranges, Expression.isLiteral) and not List.any(maps, isSome)) then return; end if;
      if Expression.contains(exp, isNonIteratorCref) then return; end if;
      ty := Type.liftArrayLeftList(Expression.typeOf(exp), list(Type.nthDimension(Expression.typeOf(r), 1) for r in ranges));
      exp := Expression.CALL(Call.TYPED_ARRAY_CONSTRUCTOR(ty, Variability.CONSTANT, Purity.PURE, exp,
        list((ComponentRef.node(n), r) threaded for n in names, r in ranges)));
      exp := Ceval.tryEvalExp(exp);
      if Expression.isLiteral(exp) then
        values := SOME(exp);
      end if;
    end iterationCoefficients;

    function evaluateCoefficient
      "replaces parameters by their bindings, like the old backend does to avoid dividing by zero"
      input output Expression coeff;
    algorithm
      for i in 1:5 loop
        coeff := SimplifyExp.simplify(Expression.map(coeff, parameterBinding));
        if Expression.isLiteral(coeff) then break; end if;
      end for;
    end evaluateCoefficient;

    function coefficient
      "the simplified derivative of a residual for the cref, NONE() if it cannot be
      differentiated, e.g. functions with function inputs. Dumps with the name if given."
      input Expression residual;
      input ComponentRef cref;
      input output DifferentiationArguments diffArgs;
      output Option<Expression> coeff;
      input String name = "";
    protected
      Expression exp;
    algorithm
      diffArgs.diffCref := cref;
      try
        if stringEmpty(name) then
          (exp, diffArgs) := Differentiate.differentiateExpression(residual, diffArgs);
          exp := SimplifyExp.simplify(exp, true);
        else
          (exp, diffArgs) := Differentiate.differentiateExpressionDump(residual, diffArgs, name);
          exp := SimplifyExp.simplifyDump(exp, true, name);
        end if;
        coeff := SOME(exp);
      else
        coeff := NONE();
      end try;
    end coefficient;

    function parameterBinding
      input output Expression exp;
    protected
      Pointer<Variable> var_ptr;
      Variable var;
    algorithm
      exp := match exp
        case Expression.CREF() guard(BVariable.checkCref(exp.cref, BVariable.isParamOrConst, sourceInfo())) algorithm
          var_ptr := BVariable.getVarPointer(exp.cref, sourceInfo());
          var := Pointer.access(var_ptr);
        then if Binding.hasExp(var.binding) then
            Expression.applySubscripts(ComponentRef.subscriptsAllWithWholeFlat(exp.cref), Binding.getExp(var.binding))
          else exp;
        else exp;
      end match;
    end parameterBinding;

    function isNonIteratorCref
      input Expression exp;
      output Boolean b;
    algorithm
      b := match exp
        case Expression.CREF() then not ComponentRef.isIterator(exp.cref);
        else false;
      end match;
    end isNonIteratorCref;

    function updateList
      input list<ComponentRef> lst;
      input Solvability sol;
      input UnorderedMap<ComponentRef, Solvability> map;
    algorithm
      for cref in lst loop
        Solvability.update(cref, sol, map);
      end for;
    end updateList;

    function categorize
      input list<ComponentRef> crefs;
      input UnorderedMap<ComponentRef, Solvability> map;
      output list<ComponentRef> XX = {};
      output list<ComponentRef> II = {};
      output list<ComponentRef> NM = {};
      output list<ComponentRef> NP = {};
      output list<ComponentRef> LV = {};
      output list<ComponentRef> LP = {};
      output list<ComponentRef> LC = {};
      output list<ComponentRef> QQ = {};
    algorithm
      for cref in crefs loop
        _ := match UnorderedMap.getSafe(cref, map, sourceInfo())
          case UNSOLVABLE()                       algorithm XX := cref :: XX; then();
          case NO_DERIVATIVE()                    algorithm XX := cref :: XX; then();
          case IMPLICIT()                         algorithm II := cref :: II; then();
          case EXPLICIT_NONLINEAR(unique = false) algorithm NM := cref :: NM; then();
          case EXPLICIT_NONLINEAR()               algorithm NP := cref :: NP; then();
          case EXPLICIT_LINEAR(vars = SOME(_))    algorithm LV := cref :: LV; then();
          case EXPLICIT_LINEAR(pars = SOME(_))    algorithm LP := cref :: LP; then();
          case EXPLICIT_LINEAR()                  algorithm LC := cref :: LC; then();
          else                                    algorithm QQ := cref :: QQ; then();
        end match;
      end for;
    end categorize;

    function filter
      "filters the cref list for all relevant crefs (checked with the rel map)
      and with solvability ranking between (and including) min and max"
      input list<ComponentRef> all_occ;
      input UnorderedMap<ComponentRef, Solvability> map;
      input UnorderedMap<ComponentRef, Integer> rel       "check for relevance";
      input Integer min;
      input Integer max;
      output list<ComponentRef> occ = {};
    protected
      Integer r;
    algorithm
      for cref in all_occ loop
        if UnorderedMap.contains(cref, rel) then
          r := rank(UnorderedMap.getSafe(cref, map, sourceInfo()));
          if r >= min and r <= max then
            occ := cref :: occ;
          end if;
        end if;
      end for;
    end filter;

    function fromStrictness
      input MatrixStrictness st;
      output Solvability sol;
    algorithm
      sol := match st
        case MatrixStrictness.LINEAR    then EXPLICIT_LINEAR(NONE(), SOME(UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual)));
        case MatrixStrictness.MATCHING  then IMPLICIT();
        case MatrixStrictness.DERIVATIVE then UNSOLVABLE();
        case MatrixStrictness.SORTING   then NO_DERIVATIVE();
        else                                 UNKNOWN();
      end match;
    end fromStrictness;

    function isNonlinearOrImplicit
      input Solvability sol;
      output Boolean b;
    algorithm
      b := match sol
        case EXPLICIT_NONLINEAR() then true;
        case IMPLICIT()           then true;
        else false;
      end match;
    end isNonlinearOrImplicit;

    function isUnsolvable
      input Solvability sol;
      output Boolean b;
    algorithm
      b := match sol
        case UNSOLVABLE()     then true;
        case NO_DERIVATIVE()  then true;
        else false;
      end match;
    end isUnsolvable;
  end Solvability;

  function collectDependenciesEquation
    "collects all relevant component references from an equation
    furthermore it collects additional data about dependency and solvability."
    input Equation eqn;
    input Partition.Kind kind;
    input UnorderedMap<ComponentRef, Integer> map "unordered map to check for relevance";
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input UnorderedSet<ComponentRef> rep_set;
    output UnorderedSet<ComponentRef> occurrences;
  protected
    list<ComponentRef> inputs, outputs, conditions;
  algorithm
    occurrences := match eqn
      local
        UnorderedSet<ComponentRef> occ1, occ2;
        Equation body;
        Slice.filterCref filter;

      case Equation.SCALAR_EQUATION() algorithm
        occ1 := collectDependencies(eqn.lhs, 0, map, dep_map, sol_map, rep_set);
        occ2 := collectDependencies(eqn.rhs, 0, map, dep_map, sol_map, rep_set);
      then UnorderedSet.union(occ1, occ2);

      case Equation.ARRAY_EQUATION() algorithm
        occ1 := collectDependencies(eqn.lhs, 0, map, dep_map, sol_map, rep_set);
        occ2 := collectDependencies(eqn.rhs, 0, map, dep_map, sol_map, rep_set);
      then UnorderedSet.union(occ1, occ2);

      case Equation.RECORD_EQUATION() algorithm
        occ1 := collectDependencies(eqn.lhs, 0, map, dep_map, sol_map, rep_set);
        occ2 := collectDependencies(eqn.rhs, 0, map, dep_map, sol_map, rep_set);
      then UnorderedSet.union(occ1, occ2);

      case Equation.ALGORITHM() algorithm
        // filter inputs for solvable (not occuring only in conditions)
        inputs := collectDependenciesAlgorithmInputs(eqn.alg.statements, eqn.alg.inputs);
        // inputs in conditions are unsolvable
        occ1 := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        collectAlgorithmConditionCrefs(eqn.alg.statements, occ1);
        (conditions, inputs) := List.splitOnTrue(inputs, function UnorderedSet.contains(set = occ1));
        // collect all crefs expanding potential records
        inputs  := List.flatten(list(collectDependenciesCref(c, 0, map, dep_map, sol_map) for c in inputs));
        conditions := List.flatten(list(collectDependenciesCref(c, 0, map, dep_map, sol_map) for c in conditions));
        outputs := List.flatten(list(collectDependenciesCref(c, 0, map, dep_map, sol_map) for c in eqn.alg.outputs));
        // create dependencies for inputs and outputs
        Dependency.addListFull(inputs, 0, dep_map, rep_set);
        Dependency.addListFull(conditions, 0, dep_map, rep_set);
        Dependency.addListFull(outputs, 0, dep_map, rep_set);
        // continuous inputs can be iterated on, discrete ones are unsolvable, outputs are solvable
        occ2 := UnorderedSet.fromList(list(BVariable.getVarName(BVariable.getVarPointer(c, sourceInfo())) for c in outputs), ComponentRef.hash, ComponentRef.isEqual);
        for cref in inputs loop
          Solvability.update(cref, if BVariable.checkCref(cref, function BVariable.isContinuous(staticAsContinuous = true), sourceInfo())
            or UnorderedSet.contains(BVariable.getVarName(BVariable.getVarPointer(cref, sourceInfo())), occ2)
            then Solvability.IMPLICIT() else Solvability.UNSOLVABLE(), sol_map);
        end for;
        Solvability.updateList(conditions, Solvability.UNSOLVABLE(), sol_map);
        Solvability.updateList(outputs, Solvability.EXPLICIT_LINEAR(NONE(), NONE()), sol_map);
      then UnorderedSet.fromList(List.flatten({inputs, outputs, conditions}), ComponentRef.hash, ComponentRef.isEqual);

      case Equation.FOR_EQUATION(body = {body}) algorithm
        // gather solvables from body
        occ1 := collectDependenciesEquation(body, kind, map, dep_map, sol_map, rep_set);
        // gather unsolvables from iterator
        occ2 := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        filter := function Slice.getDependentCref(map = map, pseudo = true);
        _ := Iterator.map(eqn.iter, function Slice.filterExp(filter = filter, acc = occ2),
          SOME(function filter(acc = occ2)), Expression.mapShallow);
        // update unsolvables
        Solvability.updateList(UnorderedSet.toList(occ2), Solvability.UNSOLVABLE(), sol_map);
      then UnorderedSet.union(occ1, occ2);

      case Equation.IF_EQUATION()
      then collectDependenciesIf(eqn.body, kind, map, dep_map, sol_map, rep_set);

      case Equation.WHEN_EQUATION()
      then collectDependenciesWhen(eqn.body, kind, map, dep_map, sol_map, rep_set);

      else UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    end match;
    updateImplicitConditionCrefs(eqn, occurrences, map, sol_map);
  end collectDependenciesEquation;

  function updateImplicitConditionCrefs
    "continuous variables in conditions are implicit if they also occur outside of the conditions,
    e.g. y in y = noEvent(if y > 0 then a else b)"
    input Equation eqn;
    input UnorderedSet<ComponentRef> occurrences;
    input UnorderedMap<ComponentRef, Integer> map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
  protected
    list<ComponentRef> candidates;
    UnorderedMap<ComponentRef, Dependency> dep_map;
    UnorderedMap<ComponentRef, Solvability> outside;
    UnorderedSet<ComponentRef> rep_set;
  algorithm
    candidates := list(cref for cref guard(Solvability.isUnsolvable(UnorderedMap.getOrDefault(cref, sol_map, Solvability.UNKNOWN()))
      and BVariable.checkCref(cref, function BVariable.isContinuous(staticAsContinuous = true), sourceInfo())) in UnorderedSet.toList(occurrences));
    if listEmpty(candidates) then return; end if;

    dep_map := UnorderedMap.new<Dependency>(ComponentRef.hash, ComponentRef.isEqual);
    outside := UnorderedMap.new<Solvability>(ComponentRef.hash, ComponentRef.isEqual);
    rep_set := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    for exp in expressionsOutsideConditions(eqn) loop
      collectDependencies(removeConditions(exp), 0, map, dep_map, outside, rep_set);
    end for;
    for cref in candidates loop
      if UnorderedMap.contains(cref, outside) and not Solvability.isUnsolvable(UnorderedMap.getSafe(cref, outside, sourceInfo())) then
        UnorderedMap.add(cref, Solvability.IMPLICIT(), sol_map);
      end if;
    end for;
  end updateImplicitConditionCrefs;

  function expressionsOutsideConditions
    input Equation eqn;
    output list<Expression> exps;
  algorithm
    exps := match eqn
      case Equation.SCALAR_EQUATION() then {eqn.lhs, eqn.rhs};
      case Equation.ARRAY_EQUATION()  then {eqn.lhs, eqn.rhs};
      case Equation.RECORD_EQUATION() then {eqn.lhs, eqn.rhs};
      case Equation.FOR_EQUATION()    then List.flatten(list(expressionsOutsideConditions(e) for e in eqn.body));
      case Equation.IF_EQUATION()     then expressionsOutsideConditionsIf(SOME(eqn.body));
      else {};
    end match;
  end expressionsOutsideConditions;

  function expressionsOutsideConditionsIf
    input Option<IfEquationBody> body_opt;
    output list<Expression> exps = {};
  protected
    Option<IfEquationBody> next = body_opt;
    IfEquationBody body;
  algorithm
    while isSome(next) loop
      SOME(body) := next;
      for eqn in body.then_eqns loop
        exps := listAppend(expressionsOutsideConditions(Pointer.access(eqn)), exps);
      end for;
      next := body.else_if;
    end while;
  end expressionsOutsideConditionsIf;

  function removeConditions
    "removes the parts of an expression that only have discrete results"
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.IF() then Expression.IF(exp.ty, Expression.EMPTY(Type.BOOLEAN()), removeConditions(exp.trueBranch), removeConditions(exp.falseBranch));
      case Expression.CALL() guard(Type.isDiscrete(Expression.typeOf(exp))) then Expression.EMPTY(Expression.typeOf(exp));
      else Expression.mapShallow(exp, removeConditions);
    end match;
  end removeConditions;

  function collectDependencies
    "collects all relevant component references from an expression
    furthermore it collects additional data about dependency and solvability."
    input Expression exp;
    input Integer depth;
    input UnorderedMap<ComponentRef, Integer> map "unknowns map to check for relevance";
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input UnorderedSet<ComponentRef> rep_set;
    output UnorderedSet<ComponentRef> set;
  algorithm
    set := match exp
      local
        Dependency dep;
        UnorderedSet<ComponentRef> set1, set2, diff;
        list<UnorderedSet<ComponentRef>> sets = {};
        Expression call_exp, delay_max;
        Call call;
        Boolean repeatLeft, repeatRight, reduce;
        Integer ind, new_depth;
        Boolean isTuple;
        list<Integer> nd_inputs;
        list<UnorderedSet<ComponentRef>> nd_sets = {};
        list<ComponentRef> nd_crefs = {};

      // add a cref dependency
      case Expression.CREF() algorithm
        set := UnorderedSet.fromList(collectDependenciesCref(exp.cref, depth, map, dep_map, sol_map), ComponentRef.hash, ComponentRef.isEqual);
        // variables in subscripts (e.g. idx in y = val[idx]) have to be known before, but cannot be solved for
        for sub in ComponentRef.subscriptsAllFlat(exp.cref) loop
          if (Subscript.isIndex(sub) or (Subscript.isSliced(sub) and not Subscript.isWhole(sub))) and not Subscript.isLiteral(sub) then
            set2 := collectDependencies(Subscript.toExp(sub), depth, map, dep_map, sol_map, rep_set);
            Solvability.updateList(UnorderedSet.toList(set2), Solvability.UNSOLVABLE(), sol_map);
            set := UnorderedSet.union(set, set2);
          end if;
        end for;
      then set;

      // add skips for arrays
      case Expression.ARRAY(literal = false) algorithm
        for i in 1:arrayLength(exp.elements) loop
          set1 := collectDependencies(exp.elements[i], depth + 1, map, dep_map, sol_map, rep_set);
          Dependency.skipList(UnorderedSet.toList(set1), depth + 1, i, dep_map);
          sets := set1 :: sets;
        end for;
      then UnorderedSet.union_list(sets, ComponentRef.hash, ComponentRef.isEqual);

      // add skips for tuples
      case Expression.TUPLE() algorithm
        ind := 1;
        for elem in exp.elements loop
          set1 := collectDependencies(elem, depth + 1, map, dep_map, sol_map, rep_set);
          Dependency.skipList(UnorderedSet.toList(set1), depth + 1, ind, dep_map);
          sets := set1 :: sets;
          ind := ind + 1;
        end for;
        set := UnorderedSet.union_list(sets, ComponentRef.hash, ComponentRef.isEqual);
      then set;

      // reduce the dependency and remove skips for these
      case Expression.SUBSCRIPTED_EXP() algorithm
        set := collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
        Dependency.updateList(UnorderedSet.toList(set), listLength(exp.subscripts), true, dep_map);
        Dependency.removeSkipsList(UnorderedSet.toList(set), dep_map);
        // collect dependencies from subscript expressions (e.g. arr[i] depends on i)
        // subscript variables are unsolvable (cannot determine i from arr[i] = c)
        for sub in exp.subscripts loop
          set2 := match sub
            case Subscript.INDEX() then collectDependencies(sub.index, 0, map, dep_map, sol_map, rep_set);
            case Subscript.SLICE() then collectDependencies(sub.slice, 0, map, dep_map, sol_map, rep_set);
            else UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
          end match;
          Solvability.updateList(UnorderedSet.toList(set2), Solvability.UNSOLVABLE(), sol_map);
          set := UnorderedSet.union(set, set2);
        end for;
      then set;

      // should not change anything
      case Expression.TUPLE_ELEMENT()   then collectDependencies(exp.tupleExp, depth, map, dep_map, sol_map, rep_set);
      case Expression.RECORD_ELEMENT()  then collectDependencies(exp.recordExp, depth, map, dep_map, sol_map, rep_set);

      case Expression.BINARY() algorithm
        set1  := collectDependencies(exp.exp1, depth, map, dep_map, sol_map, rep_set);
        set2  := collectDependencies(exp.exp2, depth, map, dep_map, sol_map, rep_set);
        // add repetitions if needed (.+, .*)
        (repeatLeft, repeatRight) := Operator.repetition(exp.operator);
        if repeatLeft then addRepetitions(set1, rep_set); end if;
        if repeatRight then addRepetitions(set2, rep_set); end if;
        // add reductions if needed
        reduce := Operator.reduction(exp.operator);
        if reduce then
          Dependency.updateList(UnorderedSet.toList(set1), 1, true, dep_map);
          Dependency.updateList(UnorderedSet.toList(set2), 1, false, dep_map);
          // a scalar result has no elements to skip to, e.g. {1, 2} * {x, y}
          if not Type.isArray(Expression.typeOf(exp)) then
            Dependency.removeSkipsList(UnorderedSet.toList(set1), dep_map);
            Dependency.removeSkipsList(UnorderedSet.toList(set2), dep_map);
          end if;
        end if;
      then UnorderedSet.union(set1, set2);

      // mostly equal to binary
      case Expression.MULTARY() algorithm
        // add repetitions if needed (.+, .*)
        (repeatLeft, repeatRight) := Operator.repetition(exp.operator);
        repeatLeft := repeatLeft or repeatRight;
        // traverse arguments
        for arg in exp.arguments loop
          set1 := collectDependencies(arg, depth, map, dep_map, sol_map, rep_set);
          // add repetitions if needed
          addRepetitionsCond(set1, arg, repeatLeft, rep_set);
          sets := set1 :: sets;
        end for;
        // traverse inverse arguments
        for arg in exp.inv_arguments loop
          set2 := collectDependencies(arg, depth, map, dep_map, sol_map, rep_set);
          // add repetitions if needed
          addRepetitionsCond(set2, arg, repeatLeft, rep_set);
          sets := set2 :: sets;
        end for;
        set := UnorderedSet.union_list(sets, ComponentRef.hash, ComponentRef.isEqual);
      then set;

      // cannot solve from lbinary
      case Expression.LBINARY() algorithm
        set1  := collectDependencies(exp.exp1, depth, map, dep_map, sol_map, rep_set);
        set2  := collectDependencies(exp.exp2, depth, map, dep_map, sol_map, rep_set);
        set   := UnorderedSet.union(set1, set2);
        Solvability.updateList(UnorderedSet.toList(set), Solvability.UNSOLVABLE(), sol_map);
      then set;

      // cannot solve from relation
      case Expression.RELATION() algorithm
        set1  := collectDependencies(exp.exp1, depth, map, dep_map, sol_map, rep_set);
        set2  := collectDependencies(exp.exp2, depth, map, dep_map, sol_map, rep_set);
        set   := UnorderedSet.union(set1, set2);
        Solvability.updateList(UnorderedSet.toList(set), Solvability.UNSOLVABLE(), sol_map);
      then set;

      // these don't really change anything, just pass on the argument
      case Expression.CAST()    then collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
      case Expression.BOX()     then collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
      case Expression.UNBOX()   then collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
      case Expression.UNARY()   then collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
      case Expression.LUNARY()  then collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
      case Expression.MUTABLE() then collectDependencies(Mutable.access(exp.exp), depth, map, dep_map, sol_map, rep_set);

      // in the size() operator nothing is solvable
      case Expression.SIZE() algorithm
        set  := collectDependencies(exp.exp, depth, map, dep_map, sol_map, rep_set);
        if isSome(exp.dimIndex) then
          set2  := collectDependencies(Util.getOption(exp.dimIndex), depth, map, dep_map, sol_map, rep_set);
          set := UnorderedSet.union(set, set2);
        end if;
        Solvability.updateList(UnorderedSet.toList(set), Solvability.UNSOLVABLE(), sol_map);
      then set;

      // variables in conditions are unsolvable and variables not occuring in both branches are implicit
      case Expression.IF() algorithm
        set1  := collectDependencies(exp.trueBranch, depth, map, dep_map, sol_map, rep_set);
        set2  := collectDependencies(exp.falseBranch, depth, map, dep_map, sol_map, rep_set);
        // variables not occuring in both branches will be tagged implicit
        diff  := UnorderedSet.sym_difference(set1, set2);
        Solvability.updateList(UnorderedSet.toList(diff), Solvability.IMPLICIT(), sol_map);
        // variables in conditions are unsolvable, their skips have to be removed and they can be repeated
        set   := collectDependencies(exp.condition, depth, map, dep_map, sol_map, rep_set);
        addRepetitions(set, rep_set);
        updateConditionCrefs(UnorderedSet.toList(set), dep_map, sol_map);
      then UnorderedSet.union_list({set, set1, set2}, ComponentRef.hash, ComponentRef.isEqual);

      // for array constructors replace all iterators (temporarily)
      case Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR(exp = call_exp)) algorithm
        for iter in call.iters loop
          call_exp := Expression.replaceIterator(call_exp, Util.tuple21(iter), Util.tuple22(iter));
        end for;
        // if these are not simplified before this step, they can only be solved implicitely
        set := collectDependencies(call_exp, depth, map, dep_map, sol_map, rep_set);
        Solvability.updateList(UnorderedSet.toList(set), Solvability.IMPLICIT(), sol_map);
      then set;

      // for reductions set the dependency to full reduction
      case Expression.CALL(call = call as Call.TYPED_REDUCTION(exp = call_exp)) algorithm
        for iter in call.iters loop
          call_exp := Expression.replaceIterator(call_exp, Util.tuple21(iter), Util.tuple22(iter));
        end for;
        set := collectDependencies(call_exp, depth, map, dep_map, sol_map, rep_set);
        Dependency.updateList(UnorderedSet.toList(set), -1, false, dep_map);
      then set;

      // sum(x) is linear in x like the reduction sum(x[i] for i)
      case Expression.CALL(call = call as Call.TYPED_CALL(arguments = {call_exp})) guard(Call.isNamed(call, "sum")) algorithm
        set := collectDependencies(call_exp, depth, map, dep_map, sol_map, rep_set);
        Dependency.updateList(UnorderedSet.toList(set), -1, false, dep_map);
        Dependency.removeSkipsList(UnorderedSet.toList(set), dep_map);
      then set;

      // delay(expr, delayTime, delayMax) with delayTime = delayMax only reads past values of expr
      case Expression.CALL(call = call as Call.TYPED_CALL(arguments = {_, call_exp, delay_max}))
        guard(Flags.getConfigBool(Flags.DELAY_BREAK_LOOP) and Expression.isEqual(call_exp, delay_max)
          and AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn)) == "delay")
      then UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);

      // for functions set the dependency to full reduction (+ repetition) and solvability to implicit
      case Expression.CALL(call = call as Call.TYPED_CALL()) algorithm
        // add depth if return type is tuple
        isTuple := Type.isTuple(call.ty);
        new_depth := if isTuple then depth + 1 else depth;
        nd_inputs := FunctionDerivative.noDerivativeInputs(call.fn.derivatives);
        ind := 1;
        for arg in call.arguments loop
          set1 := match arg
            // only the fields that are used in the function, e.g. R.T in resolve1(R, r)
            case Expression.CREF() guard(not ComponentRef.hasSubscripts(arg.cref) and BVariable.checkCref(arg.cref, BVariable.isRecord, sourceInfo()))
            then UnorderedSet.fromList(collectDependenciesCref(arg.cref, new_depth, map, dep_map, sol_map, Function.usedRecordFields(call.fn, ind)), ComponentRef.hash, ComponentRef.isEqual);
            else collectDependencies(arg, new_depth, map, dep_map, sol_map, rep_set);
          end match;
          if listMember(ind, nd_inputs) then
            nd_sets := set1 :: nd_sets;
          else
            sets := set1 :: sets;
          end if;
          ind := ind + 1;
        end for;
        set := UnorderedSet.union_list(sets, ComponentRef.hash, ComponentRef.isEqual);
        // the derivative does not differentiate noDerivative inputs, index reduction does not need
        // the equations of crefs that only occur there (e.g. the aux record of the media functions)
        if not listEmpty(nd_sets) then
          set1 := UnorderedSet.union_list(nd_sets, ComponentRef.hash, ComponentRef.isEqual);
          nd_crefs := list(cref for cref guard not UnorderedSet.contains(cref, set) in UnorderedSet.toList(set1));
          set := UnorderedSet.union(set, set1);
        end if;
        Dependency.updateList(UnorderedSet.toList(set), -1, false, dep_map);
        // discrete arguments cannot be iterated on and no argument can be solved from a
        // discrete result (e.g. integer(x)), so they are unsolvable
        for cref in UnorderedSet.toList(set) loop
          Solvability.update(cref, if not Type.isDiscrete(call.ty) and BVariable.checkCref(cref, function BVariable.isContinuous(staticAsContinuous = true), sourceInfo())
            then Solvability.IMPLICIT() else Solvability.UNSOLVABLE(), sol_map);
        end for;
        Solvability.updateList(nd_crefs, Solvability.NO_DERIVATIVE(), sol_map);
        addRepetitions(set, rep_set);
        // if the return type has to be skipped - add empty skip
        if isTuple then
          Dependency.skipList(UnorderedSet.toList(set), depth + 1, 0, dep_map);
        end if;
      then set;

      // for not inlined record constructors set the dependency to full reduction (+ repetition) and solvability to implicit
      case Expression.RECORD() algorithm
        for arg in exp.elements loop
          sets := collectDependencies(arg, depth, map, dep_map, sol_map, rep_set) :: sets;
        end for;
        set := UnorderedSet.union_list(sets, ComponentRef.hash, ComponentRef.isEqual);
        Dependency.updateList(UnorderedSet.toList(set), -1, false, dep_map);
        Solvability.updateList(UnorderedSet.toList(set), Solvability.IMPLICIT(), sol_map);
        addRepetitions(set, rep_set);
      then set;

      // nothing is solvable from ranges
      case Expression.RANGE() algorithm
        sets := collectDependencies(exp.start, depth, map, dep_map, sol_map, rep_set) :: sets;
        if isSome(exp.step) then
          sets := collectDependencies(Util.getOption(exp.step), depth, map, dep_map, sol_map, rep_set) :: sets;
        end if;
        sets := collectDependencies(exp.stop, depth, map, dep_map, sol_map, rep_set) :: sets;
        set := UnorderedSet.union_list(sets, ComponentRef.hash, ComponentRef.isEqual);
        Solvability.updateList(UnorderedSet.toList(set), Solvability.UNSOLVABLE(), sol_map);
      then set;

      else UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    end match;
  end collectDependencies;

  function collectDependenciesCref
    input ComponentRef cref;
    input Integer depth;
    input UnorderedMap<ComponentRef, Integer> map "unknowns map to check for relevance";
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input Option<UnorderedSet<String>> used_fields = NONE() "relevant fields if the cref is a record, NONE() for all";
    output list<ComponentRef> crefs;
  protected
    Pointer<Variable> var;
    Integer sk;
    list<Subscript> subs;
    list<String> fields;
    ComponentRef child_name;
    list<ComponentRef> child_crefs;
    list<list<ComponentRef>> acc_crefs = {};
    list<ComponentRef> scalar_matches;
    Boolean hasSetSub = false;
    Option<Pointer<Variable>> parent_opt;
    Pointer<Variable> parent;
    ComponentRef parent_name;
  algorithm
    for s in ComponentRef.subscriptsAllFlat(cref) loop
      // WHOLE (":") and SLICE (e.g. "1:3") are ordinary, common range subscripts
      // that the exact-match check below already handles correctly -- only a
      // literal/array-valued INDEX subscript (e.g. the "{1, 2}" in i_s[{1, 2}])
      // is the set-subscript case this function needs to special-case.
      if not Subscript.isScalar(s) and not Subscript.isSliced(s) then
        hasSetSub := true;
      end if;
    end for;

    // a cref with a set/array-valued subscript (e.g. i_s[{1, 2}], produced when a torn
    // slice's residual equation keeps its original vector-valued RHS subexpression --
    // see NBTearing.scalarSlices) must not go through the ordinary exact-match check
    // below: "map" here can use stripped (subscript-ignoring) cref equality
    // (VariablePointers' non-scalarized mode), under which i_s[{1, 2}] can spuriously
    // "contain"-match some unrelated whole-array entry for the same base variable,
    // recording that wrong, un-scalarized cref as the dependency and silently breaking
    // the seed/column mapping in fullToSparsity downstream (whose seed set is matched by
    // strict, non-stripped equality). Resolve those via their individual scalar elements
    // instead, matched strictly against map.
    if not hasSetSub and UnorderedMap.contains(cref, map) then
      if not UnorderedMap.contains(cref, dep_map) then
        UnorderedMap.add(cref, Dependency.create(ComponentRef.getSubscriptedType(cref), depth), dep_map);
      end if;
      Solvability.update(cref, Solvability.EXPLICIT_LINEAR(NONE(), NONE()), sol_map);
      crefs := {cref};
      return;
    end if;

    // a slice (e.g. i[1:2]) of variables whose elements are the unknowns is resolved via its elements as well
    if not hasSetSub and Type.isArray(ComponentRef.getSubscriptedType(cref)) and Type.hasKnownSize(ComponentRef.getSubscriptedType(cref)) and Type.sizeOf(ComponentRef.getSubscriptedType(cref)) <= Flags.getConfigInt(Flags.MAX_ARRAY_EXPANSION) then
      hasSetSub := true;
    end if;

    if hasSetSub then
      scalar_matches := list(c for c guard(UnorderedMap.contains(c, map)) in ComponentRef.scalarize(cref, false));
      if not listEmpty(scalar_matches) then
        for c in scalar_matches loop
          if not UnorderedMap.contains(c, dep_map) then
            UnorderedMap.add(c, Dependency.create(ComponentRef.getSubscriptedType(c), depth), dep_map);
          end if;
          Solvability.update(c, Solvability.EXPLICIT_LINEAR(NONE(), NONE()), sol_map);
        end for;
        crefs := scalar_matches;
        return;
      end if;
    end if;

    var := BVariable.getVarPointer(cref, sourceInfo());
    if BVariable.isRecord(var) then
      subs := ComponentRef.subscriptsAllFlat(cref);
      fields := list(Record.Field.name(f) for f in Type.recordFields(Type.arrayElementType(Variable.typeOf(Pointer.access(var)))));
      // the relevant children, the fields of nested records are collected by the recursion.
      // the skip of all crefs of a child is the position of the child in the record type
      sk := 0;
      for child in BVariable.getRecordChildren(var) loop
        child_name := BVariable.getVarName(child);
        if (BVariable.isRecord(child) or UnorderedMap.contains(child_name, map))
          and (isNone(used_fields) or UnorderedSet.contains(ComponentRef.firstName(child_name), Util.getOption(used_fields))) then
          child_crefs := collectDependenciesCref(ComponentRef.mergeSubscripts(subs, child_name), depth + 1, map, dep_map, sol_map);
          try
            sk := List.position(ComponentRef.firstName(child_name), fields);
          else
            sk := sk + 1;
          end try;
          Dependency.skipList(child_crefs, depth + 1, sk, dep_map);
          acc_crefs := child_crefs :: acc_crefs;
        end if;
      end for;
      crefs := List.flatten(listReverse(acc_crefs));
    else
      crefs := {};
      // an element of a record that is an unknown as a whole (e.g. a record parameter
      // solved by its binding) depends on the record, but cannot be solved for
      parent_opt := BVariable.getParent(var);
      while isSome(parent_opt) loop
        parent := Util.getOption(parent_opt);
        if BVariable.isArray(parent) then
          break;
        end if;
        parent_name := BVariable.getVarName(parent);
        if UnorderedMap.contains(parent_name, map) then
          if not UnorderedMap.contains(parent_name, dep_map) then
            UnorderedMap.add(parent_name, Dependency.create(ComponentRef.getSubscriptedType(parent_name), depth), dep_map);
          end if;
          Solvability.update(parent_name, Solvability.UNSOLVABLE(), sol_map);
          crefs := {parent_name};
          break;
        end if;
        parent_opt := BVariable.getParent(parent);
      end while;
    end if;
  end collectDependenciesCref;

  function addRepetitionsCond
    "adds component references from a set to the repetition set,
    only if the expression they appear in is of size 1"
    input UnorderedSet<ComponentRef> occ;
    input Expression exp;
    input Boolean isRep;
    input UnorderedSet<ComponentRef> rep_set;
  algorithm
    if isRep and Type.sizeOf(Expression.typeOf(exp)) == 1 then
      addRepetitions(occ, rep_set);
    end if;
  end addRepetitionsCond;

  function addRepetitions
    "adds component references to the repetition set"
    input UnorderedSet<ComponentRef> occ;
    input UnorderedSet<ComponentRef> rep_set;
  algorithm
    for cref in UnorderedSet.toList(occ) loop
      UnorderedSet.add(cref, rep_set);
    end for;
  end addRepetitions;

  function collectDependenciesIf
    "collects all relevant component references from an if equation body
    furthermore it collects additional data about dependency and solvability.
    variables in conditions and variables not contained in all branches are unsolvable"
    input IfEquationBody body;
    input Partition.Kind kind;
    input UnorderedMap<ComponentRef, Integer> map "unordered map to check for relevance";
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input UnorderedSet<ComponentRef> rep_set;
    output UnorderedSet<ComponentRef> set;
  protected
    list<UnorderedSet<ComponentRef>> sets1 = {};
    UnorderedSet<ComponentRef> set1, set2, diff;
  algorithm
    // variables in conditions are unsolvable, repeated and get their skips removed
    set := collectDependencies(body.condition, 0, map, dep_map, sol_map, rep_set);
    addRepetitions(set, rep_set);
    updateConditionCrefs(UnorderedSet.toList(set), dep_map, sol_map);

    // get variables from 'then' branch
    for eqn in body.then_eqns loop
      sets1  := collectDependenciesEquation(Pointer.access(eqn), kind, map, dep_map, sol_map, rep_set) :: sets1;
    end for;

    // if there is an 'else' branch, mark those not occuring in both as implicit (maybe it should be unsolvable?)
    if isSome(body.else_if) then
      set1 := UnorderedSet.union_list(sets1, ComponentRef.hash, ComponentRef.isEqual);
      set2 := collectDependenciesIf(Util.getOption(body.else_if), kind, map, dep_map, sol_map, rep_set);
      diff  := UnorderedSet.sym_difference(set1, set2);
      Solvability.updateList(UnorderedSet.toList(diff), Solvability.IMPLICIT(), sol_map);
      set := UnorderedSet.union_list({set, set1, set2}, ComponentRef.hash, ComponentRef.isEqual);
    else
      set := UnorderedSet.union_list(set :: sets1, ComponentRef.hash, ComponentRef.isEqual);
    end if;
  end collectDependenciesIf;

  function collectDependenciesWhen
    "collects all relevant component references from a when equation body
    furthermore it collects additional data about dependency and solvability.
    variables assigned on the left hand side are solvable,
    variables from the right hand side (-lhs variables) are unsolvable"
    input WhenEquationBody body;
    input Partition.Kind kind;
    input UnorderedMap<ComponentRef, Integer> map "unordered map to check for relevance";
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input UnorderedSet<ComponentRef> rep_set;
    output UnorderedSet<ComponentRef> set;
  protected
    UnorderedSet<ComponentRef> set1 "solvables";
    UnorderedSet<ComponentRef> set2 "potentially unsolvables";
    UnorderedSet<ComponentRef> diff "set2 / set1 unsolvables";
    list<UnorderedSet<ComponentRef>> lst = {}, lst1, lst2;
    list<tuple<UnorderedSet<ComponentRef>, UnorderedSet<ComponentRef>>> tpl_lst = {};
  algorithm
    // variables in conditions are unsolvable, reduced and get their skips removed
    set := collectDependencies(body.condition, 0, map, dep_map, sol_map, rep_set);
    updateConditionCrefs(UnorderedSet.toList(set), dep_map, sol_map);

    // make condition repeat if the body is larger than 1
    if sum(WhenStatement.size(stmt, true) for stmt in body.when_stmts) > 1 then
      addRepetitions(set, rep_set);
    end if;

    // collect all dependencies from the statments
    for stmt in body.when_stmts loop
      tpl_lst := collectDependenciesStmt(stmt, map, dep_map, sol_map, rep_set) :: tpl_lst;
    end for;

    // create the two sets for solvables and potentially unsovables
    (lst1, lst2) := List.unzip(tpl_lst);
    set1 := UnorderedSet.union_list(lst1, ComponentRef.hash, ComponentRef.isEqual);
    set2 := UnorderedSet.union_list(lst2, ComponentRef.hash, ComponentRef.isEqual);

    // get the set difference to determine the unsolvables and tag them as such
    diff := UnorderedSet.difference(set2, set1);
    Solvability.updateList(UnorderedSet.toList(diff), Solvability.UNSOLVABLE(), sol_map);

    // traverse else when if it exists
    if isSome(body.else_when) then
      lst := collectDependenciesWhen(Util.getOption(body.else_when), kind, map, dep_map, sol_map, rep_set) :: lst;
    end if;
    set := UnorderedSet.union_list(set :: set1 :: set2 :: lst, ComponentRef.hash, ComponentRef.isEqual);
  end collectDependenciesWhen;

  function collectDependenciesStmt
    "collects all relevant component references from a when statement
    furthermore it collects additional data about dependency and solvability.
    Returns a tuple of two sets, one containing the solvables and the other
    containing potentially unsolvables"
    input WhenStatement stmt;
    input UnorderedMap<ComponentRef, Integer> map "unordered map to check for relevance";
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input UnorderedSet<ComponentRef> rep_set;
    output tuple<UnorderedSet<ComponentRef>, UnorderedSet<ComponentRef>> set_tpl;
  protected
    UnorderedSet<ComponentRef> set1 "solvable";
    UnorderedSet<ComponentRef> set2 "potentially unsolvable";
  algorithm
    set_tpl := match stmt
      case WhenStatement.ASSIGN() algorithm
        set1 := collectDependencies(stmt.lhs, 0, map, dep_map, sol_map, rep_set);
        set2 := collectDependencies(stmt.rhs, 0, map, dep_map, sol_map, rep_set);
      then (set1, set2);

      case WhenStatement.REINIT() algorithm
        set1 := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        set2 := collectDependencies(stmt.value, 0, map, dep_map, sol_map, rep_set);
      then (set1, set2);

      case WhenStatement.ASSERT() algorithm
        set1 := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        set2 := collectDependencies(stmt.condition, 0, map, dep_map, sol_map, rep_set);
        updateConditionCrefs(UnorderedSet.toList(set2), dep_map, sol_map);
      then (set1, set2);

      else algorithm
        set1 := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        set2 := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
      then (set1, set2);
    end match;
  end collectDependenciesStmt;

  function collectDependenciesAlgorithmInputs
    "collects dependencies from algorithm inputs.
    Only consider inputs that appear outside of when/if conditions"
    input list<Statement> stmts;
    input output list<ComponentRef> inputs;
  protected
    UnorderedSet<ComponentRef> candidates = UnorderedSet.fromList(inputs, ComponentRef.hash, ComponentRef.isEqual);
    UnorderedSet<ComponentRef> result = UnorderedSet.fromList(inputs, ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    for stmt in stmts loop
      collectDependenciesAlgorithmStatement(stmt, candidates, result);
    end for;
    inputs := UnorderedSet.toList(result);
  end collectDependenciesAlgorithmInputs;

  function collectDependenciesAlgorithmStatement
    input Statement stmt;
    input UnorderedSet<ComponentRef> candidates;
    input UnorderedSet<ComponentRef> result;
  algorithm
    _ := match stmt

      // actual occurence can only happen here
      case Statement.ASSIGNMENT() algorithm
        Slice.filterExp(stmt.lhs, function Equation.collectFromSet(check_set = candidates), result);
        Slice.filterExp(stmt.rhs, function Equation.collectFromSet(check_set = candidates), result);
      then ();

      // map body
      case Statement.FOR() algorithm
        for s in stmt.body loop
          collectDependenciesAlgorithmStatement(s, candidates, result);
        end for;
      then ();

      // map body
      case Statement.WHILE() algorithm
        for s in stmt.body loop
          collectDependenciesAlgorithmStatement(s, candidates, result);
        end for;
      then ();

      // skip conditions but map body
      case Statement.IF() algorithm
        for branch in stmt.branches loop
          for s in Util.tuple22(branch) loop
            collectDependenciesAlgorithmStatement(s, candidates, result);
          end for;
        end for;
      then ();

      // skip conditions but map body
      case Statement.WHEN() algorithm
        for branch in stmt.branches loop
          for s in Util.tuple22(branch) loop
            collectDependenciesAlgorithmStatement(s, candidates, result);
          end for;
        end for;
      then ();

      // all other cases do not produce an occurence
      else ();
    end match;
  end collectDependenciesAlgorithmStatement;

  function collectAlgorithmConditionCrefs
    "collects the variables of if, when and while conditions in algorithm statements"
    input list<Statement> stmts;
    input UnorderedSet<ComponentRef> crefs;
  algorithm
    for stmt in stmts loop
      () := match stmt
        case Statement.IF() algorithm
          for branch in stmt.branches loop
            Expression.apply(Util.tuple21(branch), function collectConditionCref(crefs = crefs));
            collectAlgorithmConditionCrefs(Util.tuple22(branch), crefs);
          end for;
        then ();

        case Statement.WHEN() algorithm
          for branch in stmt.branches loop
            Expression.apply(Util.tuple21(branch), function collectConditionCref(crefs = crefs));
            collectAlgorithmConditionCrefs(Util.tuple22(branch), crefs);
          end for;
        then ();

        case Statement.WHILE() algorithm
          Expression.apply(stmt.condition, function collectConditionCref(crefs = crefs));
          collectAlgorithmConditionCrefs(stmt.body, crefs);
        then ();

        case Statement.FOR() algorithm
          collectAlgorithmConditionCrefs(stmt.body, crefs);
        then ();

        else ();
      end match;
    end for;
  end collectAlgorithmConditionCrefs;

  function collectConditionCref
    input Expression exp;
    input UnorderedSet<ComponentRef> crefs;
  algorithm
    () := match exp
      case Expression.CREF() guard(not (ComponentRef.isTime(exp.cref) or ComponentRef.isIterator(exp.cref))) algorithm
        UnorderedSet.add(ComponentRef.stripSubscriptsAll(exp.cref), crefs);
      then ();
      else ();
    end match;
  end collectConditionCref;

  function updateConditionCrefs
    "variables in conditions are unsolvable, reduced and get their skips removed"
    input list<ComponentRef> crefs;
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
  algorithm
    Dependency.removeSkipsList(crefs, dep_map);
    Dependency.updateList(crefs, -1, false, dep_map);
    Solvability.updateList(crefs, Solvability.UNSOLVABLE(), sol_map);
  end updateConditionCrefs;

  function addInitialStartOccurrences
    "in the initial system start value dependencies must be included.
      - x has a start value x.start which is unfixed
      - x is iteration variable in an algebraic loop
      - the equation for x.start has to be solved before x is used"
    input UnorderedSet<ComponentRef> occs;
    input UnorderedMap<ComponentRef, Dependency> dep_map;
    input UnorderedMap<ComponentRef, Solvability> sol_map;
    input UnorderedSet<ComponentRef> rep_set;
    input Partition.Kind kind;
  protected
    Pointer<Variable> var;
  algorithm
    // only do something if its an initial partition
    if Partition.kindIsInitial(kind) then
      for cref in UnorderedSet.toList(occs) loop
        var := BVariable.getVarPointer(cref, sourceInfo());
        if not BVariable.isFixed(var) then
          () := match BVariable.getVarStart(var)
            local
              Pointer<Variable> start;
              ComponentRef start_cref;

            // only save the x -> x.start dependency not the other way around
            case SOME(start) guard(BVariable.isStart(start)) algorithm
              start_cref := ComponentRef.copySubscripts(cref, BVariable.getVarName(start));
              // add the start cref dependency in the same way the original variable occured
              // but with UNSOLVABLE as it is only relevant for sorting and cannot be solved
              UnorderedSet.add(start_cref, occs);
              UnorderedMap.add(start_cref, UnorderedMap.getSafe(cref, dep_map, sourceInfo()), dep_map);
              UnorderedMap.add(start_cref, Solvability.UNSOLVABLE(), sol_map);
              if UnorderedSet.contains(cref, rep_set) then
                UnorderedSet.add(start_cref, rep_set);
              end if;
            then ();
            else ();
          end match;
        end if;
      end for;
    end if;
  end addInitialStartOccurrences;

  annotation(__OpenModelica_Interface="nbackend");
end NBAdjacency;

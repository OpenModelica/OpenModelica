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

encapsulated package NFScriptVariables
" file:        NFScriptVariables.mo
  package:     NFScriptVariables
  description: The variables of a script.

  A value of a builtin type, an enumeration or code, or an array of those, is
  kept as a typed literal, with its arrays as arrays. Reading or assigning an
  element thus takes the same time for any size of the array. Each variable
  has its own copy of its arrays, so an element is assigned in place."

import Absyn;
import DAE;
import Expression = NFExpression;
import Subscript = NFSubscript;
import Values;

protected
import Array;
import Dimension = NFDimension;
import Error;
import EvalFunction = NFEvalFunction;
import Global;
import List;
import MetaModelica.Dangerous.listReverseInPlace;
import Record = NFRecord;
import Ceval = NFCeval;
import Type = NFType;
import TypeCheck = NFTypeCheck;
import UnorderedMap;

public
uniontype ScriptValue
  record LITERAL
    "A Boolean, Integer, Real, String, enumeration or code value, or an array
     of one of them. Code is untyped, as NFInst.instExp makes it."
    Expression exp;
  end LITERAL;

  record RECORD
    Absyn.Path path;
    list<String> fieldNames;
    list<ScriptValue> fields;
  end RECORD;

  record VALUE
    "Any other value, with the type of the expression it came from if it is
     an empty array."
    Values.Value value;
    DAE.Type ty;
  end VALUE;
end ScriptValue;

function get
  "The value of a variable. Fails if there is no variable with the name."
  input String name;
  output ScriptValue value;
algorithm
  SOME(value) := UnorderedMap.get(name, variables());
end get;

function contains
  input String name;
  output Boolean res = UnorderedMap.contains(name, variables());
end contains;

function set
  input String name;
  input ScriptValue value;
algorithm
  UnorderedMap.add(name, value, variables());
end set;

function remove
  input String name;
algorithm
  UnorderedMap.remove(name, variables());
end remove;

function names
  "The names of the variables, the most recently added first."
  output list<String> names = listReverseInPlace(UnorderedMap.keyList(variables()));
end names;

function clear
algorithm
  setGlobalRoot(Global.nfScriptVariables, NONE());
end clear;

function save
  "The variables, for restore. A script started by runScriptParallel clears
   them, and it may run on the same thread."
  output Option<UnorderedMap<String, ScriptValue>> vars = getGlobalRoot(Global.nfScriptVariables);
end save;

function restore
  input Option<UnorderedMap<String, ScriptValue>> vars;
algorithm
  setGlobalRoot(Global.nfScriptVariables, vars);
end restore;

function field
  "The value of a field of a record value. Fails if there is no such field."
  input ScriptValue value;
  input String name;
  output ScriptValue fieldValue;
protected
  list<String> names;
  list<ScriptValue> fields;
algorithm
  RECORD(fieldNames = names, fields = fields) := value;
  fieldValue := listGet(fields, List.position(name, names));
end field;

function fromExp
  "A value the new frontend evaluated, to assign to a variable."
  input Expression exp;
  output ScriptValue value;
algorithm
  value := match exp
    case Expression.INTEGER() then LITERAL(exp);
    case Expression.REAL() then LITERAL(exp);
    case Expression.STRING() then LITERAL(exp);
    case Expression.BOOLEAN() then LITERAL(exp);
    case Expression.ENUM_LITERAL() then LITERAL(exp);
    case Expression.ARRAY() guard isLiteralArray(exp) then LITERAL(copyArray(exp, literal = true));
    case Expression.RECORD() then recordFromExp(exp);
    // A code value of type VariableNames is an array of VariableName values.
    else fromValue(Expression.toDAEValue(exp), emptyArrayType(Expression.typeOf(exp)));
  end match;
end fromExp;

function fromValue
  "A value from the scripting API, to assign to a variable. The type is that
   of the variable, which gives the element type of an empty array."
  input Values.Value value;
  input DAE.Type ty;
  output ScriptValue outValue;
protected
  Expression exp;
  Boolean is_literal;
algorithm
  outValue := match value
    case Values.RECORD()
      then RECORD(value.record_, value.comp,
        list(fromValue(v, DAE.T_UNKNOWN_DEFAULT) for v in value.orderd));

    else
      algorithm
        try
          exp := literalFromValue(value, elementType(ty));
          is_literal := true;
        else
          is_literal := false;
        end try;
      then
        if is_literal then LITERAL(exp) else VALUE(value, ty);
  end match;
end fromValue;

function toValue
  input ScriptValue value;
  output Values.Value outValue;
algorithm
  outValue := match value
    case LITERAL() then Expression.toDAEValue(value.exp);
    case RECORD() then Values.RECORD(value.path, list(toValue(f) for f in value.fields), value.fieldNames, -1);
    case VALUE() then value.value;
  end match;
end toValue;

function assignElement
  "Assigns to an element or a slice of a variable that is an array."
  input String name;
  input list<Subscript> subscripts "Evaluated subscripts.";
  input Expression value "An evaluated value.";
  input SourceInfo info;
protected
  Expression arr, val;
  Type ty, val_ty;
  TypeCheck.MatchKind mk;
algorithm
  LITERAL(exp = arr as Expression.ARRAY()) := get(name);
  checkBounds(subscripts, arr, name, info);
  ty := Expression.typeOf(arr);
  val := value;

  // Code is typed once it is used.
  if not Type.isUnknown(ty) then
    ty := Type.subscript(ty, subscripts);
    val_ty := Expression.typeOf(value);
    (val, _, mk) := TypeCheck.matchTypes(val_ty, ty, val);

    if TypeCheck.isIncompatibleMatch(mk) then
      Error.addSourceMessage(Error.ASSIGN_TYPE_MISMATCH_ERROR,
        {name + Subscript.toStringList(subscripts), Expression.toString(value),
         Type.toString(ty), Type.toString(val_ty)}, info);
      fail();
    end if;

    val := Ceval.evalExp(val);
  end if;

  arr := EvalFunction.assignArrayElement(arr, subscripts,
    copyArray(val, literal = not Type.isUnknown(ty)));
  set(name, LITERAL(arr));
end assignElement;

function checkBounds
  "Reports an error and fails if a subscript is out of the bounds of an array.
   Subscripts beyond the array's dimensions are left to type checking."
  input list<Subscript> subscripts;
  input Expression arrayExp;
  input String name;
  input SourceInfo info;
protected
  Expression arr = arrayExp;
  array<Expression> elements;
  Integer index = 1;
algorithm
  for s in subscripts loop
    if not Expression.isArray(arr) then
      return;
    end if;

    Expression.ARRAY(elements = elements) := arr;

    for i in subscriptIndices(s) loop
      if i < 1 or i > arrayLength(elements) then
        Error.addSourceMessage(Error.ARRAY_INDEX_OUT_OF_BOUNDS,
          {String(i), String(index), String(arrayLength(elements)), name}, info);
        fail();
      end if;
    end for;

    if not arrayEmpty(elements) then
      arr := arrayGet(elements, 1);
    end if;

    index := index + 1;
  end for;
end checkBounds;

function subscriptIndices
  input Subscript subscript;
  output list<Integer> indices;
algorithm
  indices := match subscript
    case Subscript.INDEX() then {Expression.toInteger(subscript.index)};
    case Subscript.SLICE() then list(Expression.toInteger(e) for e in Expression.arrayElements(subscript.slice));
    else {};
  end match;
end subscriptIndices;

protected
function variables
  output UnorderedMap<String, ScriptValue> vars;
algorithm
  vars := match getGlobalRoot(Global.nfScriptVariables)
    case SOME(vars) then vars;
    else
      algorithm
        vars := UnorderedMap.new<ScriptValue>(stringHashDjb2, stringEq);
        setGlobalRoot(Global.nfScriptVariables, SOME(vars));
      then
        vars;
  end match;
end variables;

function isLiteralArray
  "Whether an array holds Boolean, Integer, Real, String or enumeration
   literals."
  input Expression exp;
  output Boolean res;
algorithm
  res := match Type.arrayElementType(Expression.typeOf(exp))
    case Type.INTEGER() then Expression.isLiteral(exp);
    case Type.REAL() then Expression.isLiteral(exp);
    case Type.STRING() then Expression.isLiteral(exp);
    case Type.BOOLEAN() then Expression.isLiteral(exp);
    case Type.ENUMERATION() then Expression.isLiteral(exp);
    else false;
  end match;
end isLiteralArray;

function copyArray
  "A copy of an array that shares no array with the original."
  input Expression exp;
  input Boolean literal;
  output Expression outExp;
algorithm
  outExp := match exp
    case Expression.ARRAY()
      then Expression.makeArray(exp.ty,
        Array.map(exp.elements, function copyArray(literal = literal)), literal);
    else exp;
  end match;
end copyArray;

function recordFromExp
  input Expression exp;
  output ScriptValue value;
protected
  Absyn.Path path;
  Type ty;
  list<Expression> elements;
  Expression e;
  list<String> names = {};
  list<ScriptValue> fields = {};
algorithm
  Expression.RECORD(path = path, ty = ty, elements = elements) := exp;

  // As Expression.toDAEValue, only the inputs of the record constructor.
  for f in Type.recordFields(ty) loop
    e :: elements := elements;

    () := match f
      case Record.Field.INPUT()
        algorithm
          names := f.name :: names;
          fields := fromExp(e) :: fields;
        then
          ();

      else ();
    end match;
  end for;

  value := RECORD(path, listReverseInPlace(names), listReverseInPlace(fields));
end recordFromExp;

function literalFromValue
  "A value as a literal. Fails for a value that is not a Boolean, Integer,
   Real, String or code value or an array of one of them, and for an array
   whose elements differ in type."
  input Values.Value value;
  input Type elementType "The element type of an empty array.";
  output Expression exp;
algorithm
  exp := match value
    case Values.INTEGER() then Expression.INTEGER(value.integer);
    case Values.REAL() then Expression.REAL(value.real);
    case Values.STRING() then Expression.STRING(value.string);
    case Values.BOOL() then Expression.BOOLEAN(value.boolean);
    case Values.CODE() then Expression.CODE(value.A, Type.UNKNOWN());

    case Values.ARRAY(valueLst = {}) guard not Type.isUnknown(elementType)
      then Expression.makeEmptyArray(Type.ARRAY(elementType,
        list(Dimension.fromInteger(d) for d in value.dimLst)));

    case Values.ARRAY(valueLst = _ :: _)
      then arrayFromElements(listArray(list(literalFromValue(v, elementType) for v in value.valueLst)));
  end match;
end literalFromValue;

function arrayFromElements
  input array<Expression> elements;
  output Expression exp;
protected
  Type ty;
algorithm
  ty := Expression.typeOf(arrayGet(elements, 1));

  if Type.isUnknown(ty) then
    true := Array.all(elements, Expression.isCode);
    exp := Expression.makeArray(Type.UNKNOWN(), elements);
  else
    true := Array.all(elements, function hasType(ty = ty));
    exp := Expression.makeArray(Type.liftArrayLeft(ty, Dimension.fromInteger(arrayLength(elements))),
      elements, literal = true);
  end if;
end arrayFromElements;

function hasType
  input Expression exp;
  input Type ty;
  output Boolean res = Type.isEqual(Expression.typeOf(exp), ty);
end hasType;

function elementType
  input DAE.Type ty;
  output Type elementType;
algorithm
  elementType := match ty
    case DAE.T_ARRAY() then elementType(ty.ty);
    case DAE.T_INTEGER() then Type.INTEGER();
    case DAE.T_REAL() then Type.REAL();
    case DAE.T_STRING() then Type.STRING();
    case DAE.T_BOOL() then Type.BOOLEAN();
    else Type.UNKNOWN();
  end match;
end elementType;


function emptyArrayType
  "The type of an empty array, which its value cannot tell."
  input Type ty;
  output DAE.Type daeType;
algorithm
  daeType := if Type.hasZeroDimension(ty) then Type.toDAE(ty) else DAE.T_UNKNOWN_DEFAULT;
end emptyArrayType;

annotation(__OpenModelica_Interface="nf_frontend");
end NFScriptVariables;

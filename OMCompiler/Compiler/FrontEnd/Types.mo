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

encapsulated package Types
" file:        Types.mo
  package:     Types
  description: Type system


  This file specifies the type system, as defined in the modelica specification.
  It contains an MetaModelica Compiler (MMC) type called Type which defines types.
  It also contains functions for determining subtyping etc.

  There are a few known problems with this module.
  It currently depends on SCode.Attributes, which in turn depends on Absyn.ArrayDim.
  However, the only things used from those modules are constants that could be moved to their own modules.

"

public import ClassInf;
public import Absyn;
public import AbsynUtil;
public import DAE;
public import TypesDump;
public import Values;
public import SCode;

protected type Binding = DAE.Binding;
protected type Const = DAE.Const;
protected type EqualityConstraint = DAE.EqualityConstraint;
protected type FuncArg = DAE.FuncArg;
protected type Properties = DAE.Properties;
protected type TupleConst = DAE.TupleConst;
protected type Type = DAE.Type;
protected type Var = DAE.Var;
protected type EqMod = DAE.EqMod;

protected import ComponentReference;
protected import ComponentReferenceBasics;
protected import Dump;
protected import Debug;
protected import Error;
protected import Expression;
protected import ExpressionSimplify;
protected import Flags;
protected import List;
protected import Print;
protected import Util;
protected import ValuesDump;
protected import DAEUtil;
protected import ClassInfUtil;
protected import ExpressionBasics;

public function isDiscreteType
  input DAE.Type inType;
  output Boolean outIsDiscrete;
algorithm
  outIsDiscrete := match inType
    case DAE.T_INTEGER() then true;
    case DAE.T_STRING() then true;
    case DAE.T_BOOL() then true;
    case DAE.T_CLOCK() then true;
    case DAE.T_ENUMERATION() then true;
    case DAE.T_SUBTYPE_BASIC() then isDiscreteType(inType.complexType);
    else false;
  end match;
end isDiscreteType;

public function isSimpleType
  "Returns true for all the builtin types, Integer, String, Real, Boolean"
  input DAE.Type inType;
  output Boolean b;
algorithm
  b := match inType
    local DAE.Type t;
    case DAE.T_REAL() then true;
    case DAE.T_INTEGER() then true;
    case DAE.T_STRING() then true;
    case DAE.T_BOOL() then true;
    // BTH
    case DAE.T_CLOCK() then true;
    case DAE.T_ENUMERATION() then true;
    case DAE.T_SUBTYPE_BASIC(complexType = t) then isSimpleType(t);
    case DAE.T_FUNCTION(funcResultType = t) then isSimpleType(t);
    else false;
  end match;
end isSimpleType;

public function isConnector
  "Returns true if the given type is a connector type, otherwise false."
  input DAE.Type inType;
  output Boolean outIsConnector;
algorithm
  outIsConnector := match inType
    case DAE.T_COMPLEX(complexClassType = ClassInf.CONNECTOR()) then true;
    case DAE.T_SUBTYPE_BASIC(complexClassType = ClassInf.CONNECTOR()) then true;
    else false;
  end match;
end isConnector;

public function isComplexType "
Author: BZ, 2008-11
This function checks wheter a type is complex AND not extending a base type."
  input DAE.Type ity;
  output Boolean b;
algorithm
  b := match ity
    local Type ty;
    case DAE.T_SUBTYPE_BASIC(complexType = ty) then isComplexType(ty);
    case DAE.T_FUNCTION(funcResultType = ty) then isComplexType(ty);
    case DAE.T_COMPLEX(varLst = _::_) then true; // not derived from baseclass
    else false;
  end match;
end isComplexType;

public function isExternalObject "Returns true if type is COMPLEX and external object (ClassInf)"
  input DAE.Type tp;
  output Boolean b;
algorithm
  b := match tp
    case DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ(_)) then true;
    else false;
  end match;
end isExternalObject;

public function expTypetoTypesType
" Converts a DAE.Type to a DAE.Type
 NOTE: This function should not be used in general, since it is not recommended to translate DAE.Type into DAE.Type."
  input DAE.Type inType;
  output DAE.Type oType;
algorithm
  oType := matchcontinue inType
    local
      Type ty,tty;
      Type at;
      DAE.Dimensions ad;
      DAE.Dimension dim;
      list<DAE.Var> vars;
      ClassInf.State CIS;
      DAE.EqualityConstraint ec;

    // convert just the array!
    case DAE.T_ARRAY(at,{dim})
  algorithm
        ty := expTypetoTypesType(at);
        tty := DAE.T_ARRAY(ty,{dim});
      then
        tty;
    case DAE.T_ARRAY(at,dim::ad)
      algorithm
        ty := expTypetoTypesType(DAE.T_ARRAY(at,ad));
        tty := DAE.T_ARRAY(ty,{dim});
      then
        tty;

    case DAE.T_COMPLEX(CIS, vars, ec)
      algorithm
        vars := List.map(vars, convertFromExpToTypesVar);
      then
        DAE.T_COMPLEX(CIS, vars, ec);

    case DAE.T_SUBTYPE_BASIC(CIS, vars, ty, ec)
      algorithm
        vars := List.map(vars, convertFromExpToTypesVar);
        ty := expTypetoTypesType(ty);
      then DAE.T_SUBTYPE_BASIC(CIS, vars, ty, ec);

    case DAE.T_METABOXED(ty)
      algorithm
        ty := expTypetoTypesType(ty);
      then DAE.T_METABOXED(ty);

    // the rest fall in line!
    else inType;

  end matchcontinue;
end expTypetoTypesType;

protected function convertFromExpToTypesVar ""
  input DAE.Var inVar;
  output DAE.Var outVar;
algorithm
  outVar := inVar;
  outVar.ty := expTypetoTypesType(inVar.ty);
end convertFromExpToTypesVar;

public function isTuple "Returns true if type is TUPLE"
  input DAE.Type tp;
  output Boolean b;
algorithm
  b := match tp
    case DAE.T_TUPLE() then true;
    else false;
  end match;
end isTuple;

public function isRecord "Returns true if type is COMPLEX and a record (ClassInf)"
  input DAE.Type tp;
  output Boolean b;
algorithm
  b := match tp
    case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(_)) then true;
    else false;
  end match;
end isRecord;

public function recordHasConstVar
  "Returns true if an record has at least one component of type CONST.
   Fails if input type ty is not an record."
  input DAE.Type ty;
  output Boolean hasConstType = false;
algorithm
  () := match ty
    case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(_)) algorithm
        for var in ty.varLst loop
          if DAEUtil.isConstVar(var) then
            hasConstType := true;
            break;
          end if;
        end for;
      then();
    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because input type is not a record."});
    then fail();
  end match;
end recordHasConstVar;

public function getRecordPath "gets the record path"
  input DAE.Type tp;
  output Absyn.Path p;
algorithm
  p := match tp
    case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(p))
      then p;
  end match;
end getRecordPath;

public function getVarType "Return the Type of a Var"
  input DAE.Var v;
  output DAE.Type tp;
algorithm
  tp := match v
    case DAE.TYPES_VAR(ty = tp) then tp;
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"Types.getVarType failed"});
      then fail();
  end match;
end getVarType;

public function isReal "Returns true if type is Real"
  input DAE.Type tp;
  output Boolean res;
algorithm
  res := isScalarReal(arrayElementType(tp));
end isReal;

public function isScalarReal
  input DAE.Type inType;
  output Boolean outIsScalarReal;
algorithm
  outIsScalarReal := match inType
    local
      Type ty;

    case DAE.T_REAL() then true;
    case DAE.T_SUBTYPE_BASIC(complexType = ty) then isScalarReal(ty);
    else false;
  end match;
end isScalarReal;

public function isRealOrSubTypeReal "
Author BZ 2008-05
This function verifies if it is some kind of a Real type we are working with."
  input DAE.Type inType;
  output Boolean b;
protected
  Boolean lb1, lb2;
algorithm
  lb1 := isReal(inType);
  lb2 := equivtypes(inType, DAE.T_REAL_DEFAULT);
  b := lb1 or lb2;
end isRealOrSubTypeReal;

public function isIntegerOrSubTypeInteger "
Author BZ 2009-02
This function verifies if it is some kind of an Integer type we are working with."
  input DAE.Type inType;
  output Boolean b;
protected
  Boolean lb1, lb2;
algorithm
  lb1 := isInteger(inType);
  lb2 := equivtypes(inType, DAE.T_INTEGER_DEFAULT);
  b := lb1 or lb2;
end isIntegerOrSubTypeInteger;

public function isEnumerationOrSubTypeEnumeration "
This function verifies if it is some kind of an Enumeration type we are working with."
  input DAE.Type inType;
  output Boolean b;
protected
  Boolean lb1, lb2;
algorithm
  lb1 := isEnumeration(inType);
  lb2 := equivtypes(inType, DAE.T_ENUMERATION_DEFAULT);
  b := lb1 or lb2;
end isEnumerationOrSubTypeEnumeration;

protected function isClockOrSubTypeClock1
  input DAE.Type inType;
  output Boolean b;
protected
  Boolean lb1, lb2, lb3;
algorithm
  lb1 := isClock(inType);
  lb2 := equivtypes(inType, DAE.T_CLOCK_DEFAULT);
  lb3 := not equivtypes(inType, DAE.T_UNKNOWN_DEFAULT);
  b := lb1 or (lb2 and lb3);
end isClockOrSubTypeClock1;

public function isClockOrSubTypeClock
  input DAE.Type inType;
  output Boolean b;
algorithm
  b := match inType
    local
      DAE.Type ty;
    case DAE.T_FUNCTION(funcResultType=ty)
      then isClockOrSubTypeClock1(ty);
    else isClockOrSubTypeClock1(inType);
  end match;
end isClockOrSubTypeClock;

public function isBooleanOrSubTypeBoolean
"@author: adrpo
 This function verifies if it is some kind of a Boolean type we are working with."
  input DAE.Type inType;
  output Boolean b;
protected
  Boolean lb1, lb2;
algorithm
  lb1 := isBoolean(inType);
  lb2 := equivtypes(inType, DAE.T_BOOL_DEFAULT);
  b := lb1 or lb2;
end isBooleanOrSubTypeBoolean;

public function isStringOrSubTypeString
"@author: adrpo
 This function verifies if it is some kind of a String type we are working with."
  input DAE.Type inType;
  output Boolean b;
protected
  Boolean lb1, lb2;
algorithm
  lb1 := isString(inType);
  lb2 := equivtypes(inType, DAE.T_STRING_DEFAULT);
  b := lb1 or lb2;
end isStringOrSubTypeString;

public function isIntegerOrRealOrSubTypeOfEither
  "Checks if a type is either some Integer or Real type."
  input DAE.Type t;
  output Boolean b;
algorithm
  b := match t
    case _ guard isRealOrSubTypeReal(t) then true;
    case _ guard isIntegerOrSubTypeInteger(t) then true;
    else false;
  end match;
end isIntegerOrRealOrSubTypeOfEither;

public function isClock
  input DAE.Type tp;
  output Boolean res;
algorithm
  res := isScalarClock(arrayElementType(tp));
end isClock;

public function isScalarClock
  input DAE.Type inType;
  output Boolean res;
algorithm
  res := match inType
  local
    Type ty;
  case DAE.T_CLOCK() then true;
  case DAE.T_SUBTYPE_BASIC(complexType = ty) then isScalarClock(ty);
  else false;
  end match;
end isScalarClock;

public function isInteger "Returns true if type is Integer"
  input DAE.Type tp;
  output Boolean res;
algorithm
  res := isScalarInteger(arrayElementType(tp));
end isInteger;

public function isScalarInteger
  input DAE.Type inType;
  output Boolean outIsScalarInteger;
algorithm
  outIsScalarInteger := match inType
    local
      Type ty;

    case DAE.T_INTEGER() then true;
    case DAE.T_SUBTYPE_BASIC(complexType = ty) then isScalarInteger(ty);
    else false;
  end match;
end isScalarInteger;

public function isBoolean "Returns true if type is Boolean"
  input DAE.Type tp;
  output Boolean res;
algorithm
  res := isScalarBoolean(arrayElementType(tp));
end isBoolean;

public function isScalarBoolean
  input DAE.Type inType;
  output Boolean outIsScalarBoolean;
algorithm
  outIsScalarBoolean := match inType
    local
      Type ty;

    case DAE.T_BOOL() then true;
    case DAE.T_SUBTYPE_BASIC(complexType = ty) then isScalarBoolean(ty);
    else false;
  end match;
end isScalarBoolean;

public function isNonscalarArray
  "Returns true if Type is an nonscalar array (array of arrays)."
  input DAE.Type inType;
  input DAE.Dimensions inDims;
  output Boolean outBoolean;
algorithm
  outBoolean := matchcontinue (inType,inDims)
      local
        Type t;
        list<Type> tys;
        Boolean b;
    // several (at least 2) dimensions means array!
    case (_, _::_::_) then true;
    // if the type is an array, then is an array
    case (DAE.T_ARRAY(),_) then true;
    // if is a type extending basic type
    case (DAE.T_SUBTYPE_BASIC(complexType = t),_) then isNonscalarArray(t, {});
    case (DAE.T_TUPLE(types = tys), _)
      algorithm
        b := List.applyAndFold1(tys, boolOr, isNonscalarArray, {}, false);
      then
        b;
    else false;
  end matchcontinue;
end isNonscalarArray;

public function isArray
  "Returns true if the given type is an array type."
  input DAE.Type inType;
  output Boolean outIsArray;
algorithm
  outIsArray := match inType
    case DAE.T_ARRAY() then true;
    case DAE.T_SUBTYPE_BASIC() then isArray(inType.complexType);
    case DAE.T_FUNCTION() then isArray(inType.funcResultType);
    else false;
  end match;
end isArray;

public function isEmptyArray
  input DAE.Type inType;
  output Boolean outBoolean;
algorithm
  outBoolean := match inType
    case DAE.T_ARRAY(dims = {DAE.DIM_INTEGER(0)}) then true;
    else false;
  end match;
end isEmptyArray;

public function isString "Return true if Type is the builtin String type."
  input DAE.Type inType;
  output Boolean outBoolean;
algorithm
  outBoolean := match inType
    case DAE.T_STRING() then true;
    else false;
  end match;
end isString;

public function isEnumeration "Return true if Type is the enumeration type."
  input DAE.Type inType;
  output Boolean outBoolean;
algorithm
  outBoolean := match arrayElementType(inType)
    case DAE.T_ENUMERATION() then true;
    else false;
  end match;
end isEnumeration;

public function numberOfDimensions "Return the number of dimensions of a Type."
  input DAE.Type inType;
  output Integer outInteger;
algorithm
  outInteger := match inType
    local
      Integer n;
      Type t;
      DAE.Dimensions dims;

    case DAE.T_ARRAY(ty = t, dims = dims)
      algorithm
        n := numberOfDimensions(t);
        n := n + listLength(dims);
      then
        n;
    case DAE.T_SUBTYPE_BASIC(complexType = t)
      algorithm
        n := numberOfDimensions(t);
      then n;
    else 0;
  end match;
end numberOfDimensions;

public function dimensionsKnown
  "Returns true if the dimensions of the type is known."
  input DAE.Type inType;
  output Boolean outRes;
algorithm
  outRes := match inType
    local
      DAE.Dimension d;
      DAE.Dimensions dims;
      Type tp;

    case DAE.T_ARRAY(dims = d::dims, ty = tp) guard Expression.dimensionKnown(d) and dimensionsKnown(DAE.T_ARRAY(tp, dims))
      then
        true;

    case DAE.T_ARRAY(dims = {}, ty = tp) guard dimensionsKnown(tp)
      then
        true;

    case DAE.T_ARRAY()
      then false;

    case DAE.T_SUBTYPE_BASIC(complexType = tp)
      then dimensionsKnown(tp);

    else true;
  end match;
end dimensionsKnown;

public function getDimensionSizes "Return the dimension sizes of a Type."
  input DAE.Type inType;
  output list<Integer> outIntegerLst;
algorithm
  outIntegerLst := matchcontinue inType
    local
      list<Integer> res;
      DAE.Dimension d;
      DAE.Dimensions dims;
      Integer i;
      Type tp;

    case DAE.T_ARRAY(dims = d::dims,ty = tp)
      algorithm
        i := Expression.dimensionSize(d);
        res := getDimensionSizes(DAE.T_ARRAY(tp, dims));
      then
        (i :: res);

    case DAE.T_ARRAY(dims = _::dims, ty = tp)
      algorithm
        res := getDimensionSizes(DAE.T_ARRAY(tp, dims));
      then
        (0 :: res);

    case DAE.T_ARRAY(dims = {},ty = tp)
      algorithm
        res := getDimensionSizes(tp);
      then
        res;

    case DAE.T_SUBTYPE_BASIC(complexType=tp)
      then getDimensionSizes(tp);

    else
      algorithm
        false := arrayType(inType);
      then
        {};
  end matchcontinue;
end getDimensionSizes;

public function getDimensionProduct "Return the dimension sizes of a Type."
  input DAE.Type inType;
  output Integer sz;
algorithm
  sz := match inType
    local
      DAE.Dimensions dims;
      Type tp;

    case DAE.T_ARRAY(dims = dims,ty = tp)
      then product(Expression.dimensionSize(d) for d in dims) * getDimensionProduct(tp);

    case DAE.T_SUBTYPE_BASIC(complexType=tp)
      then getDimensionProduct(tp);

    else
      algorithm
        false := arrayType(inType);
      then 1;
  end match;
end getDimensionProduct;

public function valuesToVars "Translates a list of Values.Value to a Var list, using a list
  of identifiers as component names.
  Used e.g. when retrieving the type of a record value."
  input list<Values.Value> inValuesValueLst;
  input list<DAE.Ident> inExpIdentLst;
  output list<DAE.Var> outVarLst;
algorithm
  outVarLst := matchcontinue (inValuesValueLst,inExpIdentLst)
    local
      Type tp;
      list<DAE.Var> rest;
      Values.Value v;
      list<Values.Value> vs;
      String id;
      list<String> ids;

    case ({},{}) then {};
    case ((v :: vs),(id :: ids))
      algorithm
        tp := typeOfValue(v);
        rest := valuesToVars(vs, ids);
      then
        (DAE.TYPES_VAR(id, DAE.dummyAttrVar, tp, DAE.UNBOUND(), false, NONE()) :: rest);

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("-values_to_vars failed\n");
      then
        fail();
  end matchcontinue;
end valuesToVars;

public function typeOfValue "author: PA
  Returns the type of a Values.Value.
  Some information is lost in the translation, like attributes
  of the builtin type."
  input Values.Value inValue;
  output DAE.Type outType;
algorithm
  outType := matchcontinue inValue
    local
      Type tp;
      Integer dim1,index;
      Values.Value v;
      list<Values.Value> vs,vl;
      list<DAE.Type> ts;
      list<DAE.Var> vars;
      String str;
      Absyn.Path cname,path,utPath;
      list<String> ids;
      list<DAE.Exp> explist;
      Values.Value valType;


    case Values.EMPTY(ty = valType) then typeOfValue(valType);

    case Values.INTEGER() then (DAE.T_INTEGER_DEFAULT);
    case Values.REAL() then (DAE.T_REAL_DEFAULT);
    case Values.STRING() then (DAE.T_STRING_DEFAULT);
    case Values.BOOL() then (DAE.T_BOOL_DEFAULT);
    case Values.ENUM_LITERAL(name = path, index = index)
      algorithm
        path := AbsynUtil.pathPrefix(path);
      then DAE.T_ENUMERATION(SOME(index), path, {}, {}, {});

    case Values.ARRAY(valueLst = (v :: vs))
      algorithm
        tp := typeOfValue(v);
        dim1 := listLength((v :: vs));
      then
        DAE.T_ARRAY(tp, {DAE.DIM_INTEGER(dim1)});

    case Values.ARRAY(valueLst = ({}))
      algorithm
      then
        DAE.T_ARRAY(DAE.T_UNKNOWN_DEFAULT, {DAE.DIM_INTEGER(0)});

    case Values.TUPLE(valueLst = vs)
      algorithm
        ts := List.map(vs, typeOfValue);
      then DAE.T_TUPLE(ts,NONE());

    case Values.RECORD(record_ = cname,orderd = vl,comp = ids, index = -1)
      algorithm
        vars := valuesToVars(vl, ids);
      then DAE.T_COMPLEX(ClassInf.RECORD(cname),vars,NONE());

    case Values.NORETCALL() then DAE.T_NORETCALL_DEFAULT;

    case Values.CODE(A=Absyn.C_TYPENAME())
      then DAE.T_CODE(DAE.C_TYPENAME());

    case Values.CODE(A=Absyn.C_VARIABLENAME())
      then DAE.T_CODE(DAE.C_VARIABLENAME());

    case Values.CODE(A=Absyn.C_EXPRESSION())
      then DAE.T_CODE(DAE.C_EXPRESSION());

    case Values.CODE(A=Absyn.C_MODIFICATION())
      then DAE.T_CODE(DAE.C_MODIFICATION());

    case v
      algorithm
        str := "- Types.typeOfValue failed: " + ValuesDump.valString(v);
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then
        fail();
  end matchcontinue;
end typeOfValue;

public function basicType "Test whether a type is one of the builtin types."
  input DAE.Type inType;
  output Boolean outBoolean;
algorithm
  outBoolean := match inType
    case DAE.T_INTEGER() then true;
    case DAE.T_REAL() then true;
    case DAE.T_STRING() then true;
    case DAE.T_BOOL() then true;
    // BTH
    case DAE.T_CLOCK() then true;
    case DAE.T_ENUMERATION() then true;
    else false;
  end match;
end basicType;

public function arrayType "Test whether a type is an array type."
  input DAE.Type inType;
  output Boolean outBoolean;
algorithm
  outBoolean := match inType
    case DAE.T_ARRAY() then true;
    else false;
  end match;
end arrayType;

protected function setVarType "Sets a DAE.Var's type"
  input DAE.Var var;
  input DAE.Type ty;
  output DAE.Var outV = var;
algorithm
  outV.ty := ty;
end setVarType;

public function equivtypes "This is the type equivalence function.  It is defined in terms of
  the subtype function.  Two types are considered equivalent if they
  are subtypes of each other."
  input DAE.Type t1;
  input DAE.Type t2;
  output Boolean outBoolean;
algorithm
  outBoolean := subtype(t1, t2) and subtype(t2, t1);
end equivtypes;

public function equivtypesOrRecordSubtypeOf
  "Like equivtypes but accepts non-typeconverted records as well (for connections)."
  input DAE.Type t1;
  input DAE.Type t2;
  output Boolean outBoolean;
algorithm
  outBoolean := subtype(t1, t2, false /* Allow record names to differ */) and subtype(t2, t1, false);
end equivtypesOrRecordSubtypeOf;

public function subtype "Is the first type a subtype of the second type?
  This function specifies the rules for subtyping in Modelica."
  input DAE.Type inType1;
  input DAE.Type inType2;
  input Boolean requireRecordNamesEqual = true;
  output Boolean outBoolean;
algorithm
  outBoolean := matchcontinue (inType1, inType2)
    local
      Boolean res, b1, b2;
      String l1,l2;
      list<DAE.Var> els1,els2;
      Absyn.Path p1,p2;
      DAE.Type t1,t2,tp2,tp1;
      ClassInf.State st1,st2;
      list<DAE.Type> type_list1,type_list2,tList1,tList2;
      list<String> names1, names2;
      DAE.Dimension dim1,dim2;
      DAE.Dimensions dlst1, dlst2;
      list<DAE.FuncArg> farg1,farg2;
      DAE.CodeType c1,c2;

    case (DAE.T_ANYTYPE(), _) then true;
    case (_, DAE.T_ANYTYPE()) then true;
    case (DAE.T_INTEGER(), DAE.T_INTEGER()) then true;
    case (DAE.T_REAL(), DAE.T_REAL()) then true;
    case (DAE.T_STRING(), DAE.T_STRING()) then true;
    case (DAE.T_BOOL(), DAE.T_BOOL()) then true;
    // BTH
    case (DAE.T_CLOCK(), DAE.T_CLOCK()) then true;

    case (DAE.T_ENUMERATION(names = {}), DAE.T_ENUMERATION()) then true;
    case (DAE.T_ENUMERATION(), DAE.T_ENUMERATION(names = {})) then true;

    case (DAE.T_ENUMERATION(names = names1),
          DAE.T_ENUMERATION(names = names2))
      algorithm
        res := List.isEqualOnTrue(names1, names2, stringEq);
      then
        res;

    case (DAE.T_ARRAY(dims = dlst1 as _::_::_, ty = t1),
          DAE.T_ARRAY(dims = dlst2 as _::_::_, ty = t2))
      algorithm
        true := Expression.dimsEqual(dlst1, dlst2);
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    // try dims as list vs. dims as tree
    // T_ARRAY(a::b::c) vs. T_ARRAY(a, T_ARRAY(b, T_ARRAY(c)))
    case (DAE.T_ARRAY(dims = {dim1}, ty = t1),
          DAE.T_ARRAY(dims = dim2::(dlst2 as _::_), ty = t2))
      algorithm
        true := Expression.dimensionsEqual(dim1, dim2);
        true := subtype(t1, DAE.T_ARRAY(t2, dlst2), requireRecordNamesEqual);
      then
        true;

    // try subtype of dimension list vs. dimension tree
    case (DAE.T_ARRAY(dims = dim1::(dlst1 as _::_), ty = t1),
          DAE.T_ARRAY(dims = {dim2}, ty = t2))
      algorithm
        true := Expression.dimensionsEqual(dim1, dim2);
        true := subtype(DAE.T_ARRAY(t1, dlst1), t2, requireRecordNamesEqual);
      then
        true;

    case (DAE.T_ARRAY(ty = t1),DAE.T_ARRAY(dims = {DAE.DIM_UNKNOWN()}, ty = t2))
      algorithm
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    case (DAE.T_ARRAY(dims = {DAE.DIM_UNKNOWN()}, ty = t1),DAE.T_ARRAY(ty = t2))
      algorithm
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    case (DAE.T_ARRAY(dims = {DAE.DIM_EXP()}, ty = t1),
          DAE.T_ARRAY(dims = {DAE.DIM_EXP()}, ty = t2))
      algorithm
        /* HUGE TODO: FIXME: After MSL is updated? */
        // true = ExpressionBasics.expEqual(e1,e2);
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    case (DAE.T_ARRAY(ty = t1),
          DAE.T_ARRAY(dims = {DAE.DIM_EXP()}, ty = t2))
      algorithm
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    case (DAE.T_ARRAY(dims = {DAE.DIM_EXP()}, ty = t1),
          DAE.T_ARRAY(ty = t2))
      algorithm
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    // Array
    case (DAE.T_ARRAY(dims = {dim1}, ty = t1),DAE.T_ARRAY(dims = {dim2}, ty = t2))
      algorithm
        /*
        true = boolOr(Expression.dimensionsKnownAndEqual(dim1, dim2),
                      Expression.dimensionsEqualAllowZero(dim1, dim2));
        */
        true := Expression.dimensionsKnownAndEqual(dim1, dim2);
        true := subtype(t1, t2, requireRecordNamesEqual);
      then
        true;

    // External objects use a nominal type system
    case (DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ(p1)),
          DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ(p2)))
      then
        AbsynUtil.pathEqual(p1,p2);

    // Complex type
    case (DAE.T_COMPLEX(complexClassType = st1,varLst = els1),
          DAE.T_COMPLEX(complexClassType = st2,varLst = els2))
      algorithm
        true := classTypeEqualIfRecord(st1, st2) or not requireRecordNamesEqual "We need to add a cast from one record to another";
        true := listLength(els1) == listLength(els2);
        true := subtypeVarlist(els1, els2);
      then
        true;

    // A complex type that extends a basic type is checked against the baseclass basic type
    case (DAE.T_SUBTYPE_BASIC(complexType = tp1),tp2)
      algorithm
        res := subtype(tp1, tp2, requireRecordNamesEqual);
      then
        res;

    // A complex type that extends a basic type is checked against the baseclass basic type
    case (tp1,DAE.T_SUBTYPE_BASIC(complexType = tp2))
      algorithm
        res := subtype(tp1, tp2, requireRecordNamesEqual);
      then
        res;

    // Check of tuples, similar to complex. Just that identifier name do not have to be checked. Only types are checked.
    case (DAE.T_TUPLE(types = type_list1),
          DAE.T_TUPLE(types = type_list2))
      algorithm
        true := subtypeTypelist(type_list1, type_list2, requireRecordNamesEqual);
      then
        true;

    // Part of MetaModelica extension. KS
    case (DAE.T_METABOXED(ty = t1),DAE.T_METABOXED(ty = t2))
      then subtype(t1,t2,requireRecordNamesEqual);
    case (DAE.T_METABOXED(ty = t1),t2) algorithm true := isBoxedType(t2); then subtype(t1,t2,requireRecordNamesEqual);
    case (t1,DAE.T_METABOXED(ty = t2)) algorithm true := isBoxedType(t1); then subtype(t1,t2,requireRecordNamesEqual);

    case (DAE.T_METAPOLYMORPHIC(name = l1),DAE.T_METAPOLYMORPHIC(name = l2)) then l1 == l2;
    case (DAE.T_UNKNOWN(),_) then true;
    case (_,DAE.T_UNKNOWN()) then true;
    case (DAE.T_NORETCALL(),DAE.T_NORETCALL()) then true;

    // MM Function Reference
    case (DAE.T_FUNCTION(funcArg = farg1,funcResultType = t1),DAE.T_FUNCTION(funcArg = farg2,funcResultType = t2))
      algorithm
        tList1 := list(traverseType(funcArgType(t), 1, unboxedTypeTraverseHelper) for t in farg1);
        tList2 := list(traverseType(funcArgType(t), 1, unboxedTypeTraverseHelper) for t in farg2);
        t1 := traverseType(t1, 1, unboxedTypeTraverseHelper);
        t2 := traverseType(t2, 1, unboxedTypeTraverseHelper);
        true := subtypeTypelist(tList1,tList2,requireRecordNamesEqual);
        true := subtype(t1,t2,requireRecordNamesEqual);
      then true;

    case (DAE.T_FUNCTION_REFERENCE_VAR(functionType = t1),DAE.T_FUNCTION_REFERENCE_VAR(functionType = t2))
      then subtype(t1,t2);

    case (DAE.T_CODE(ty = c1),DAE.T_CODE(ty = c2)) then valueEq(c1,c2);

    else
      algorithm
        /* Uncomment for debugging
        l1 = TypesDump.unparseType(t1);
        l2 = TypesDump.unparseType(t2);
        l1 = stringAppendList({"- Types.subtype failed:\n  t1=",l1,"\n  t2=",l2});
        print(l1);
        */
      then false;
  end matchcontinue;
end subtype;

protected function subtypeTypelist "PR. function: subtypeTypelist
  This function checks if the both Type lists matches types, element by element."
  input list<DAE.Type> inTypeLst1;
  input list<DAE.Type> inTypeLst2;
  input Boolean requireRecordNamesEqual;
  output Boolean outBoolean;
algorithm
  outBoolean := match (inTypeLst1, inTypeLst2)
    local
      Type t1,t2;
      list<DAE.Type> rest1,rest2;

    case ({}, {}) then true;
    case ((t1 :: rest1), (t2 :: rest2)) guard subtype(t1, t2, requireRecordNamesEqual)
      then subtypeTypelist(rest1, rest2, requireRecordNamesEqual);
    else false;  /* default */
  end match;
end subtypeTypelist;

protected function subtypeVarlist "This function checks if the Var list in the first list is a
  subset of the list in the second argument.  More precisely, it
  checks if, for each Var in the second list there is a Var in
  the first list with a type that is a subtype of the Var in the
  second list."
  input list<DAE.Var> inVarLst1;
  input list<DAE.Var> inVarLst2;
  output Boolean outBoolean;
algorithm
  outBoolean := matchcontinue (inVarLst1,inVarLst2)
    local
      DAE.Type t1,t2;
      list<DAE.Var> l,vs;
      String n;

    case (_,{}) then true;

    case (l,(DAE.TYPES_VAR(name = n,ty = t2) :: vs))
      algorithm
        DAE.TYPES_VAR(ty = t1) := varlistLookup(l, n);
        true := subtype(t1, t2, false);
      then subtypeVarlist(l, vs);

    else false;  /* default */
  end matchcontinue;
end subtypeVarlist;

public function varlistLookup "Given a list of Var and a name, this function finds any Var with the given name."
  input list<DAE.Var> inVarLst;
  input String inIdent;
  output DAE.Var outVar;
protected
  String name;
algorithm
  for var in inVarLst loop
    DAE.TYPES_VAR(name = name) := var;

    if name == inIdent then
      outVar := var;
      return;
    end if;
  end for;

  fail();
end varlistLookup;

public function lookupComponent "This function finds a subcomponent by name."
  input DAE.Type inType;
  input String inIdent;
  output DAE.Var outVar;
algorithm
  outVar := matchcontinue (inType,inIdent)
    local
      DAE.Var v;
      DAE.Type t,ty;
      String n,id;
      list<DAE.Var> cs;
      DAE.Dimension dim;

    case (t,n)
      algorithm
        true := basicType(t);
        v := lookupInBuiltin(t, n);
      then
        v;

    case (DAE.T_COMPLEX(varLst = cs),id)
      algorithm
        v := lookupComponent2(cs, id);
      then
        v;

    case (DAE.T_SUBTYPE_BASIC(varLst = cs),id)
      algorithm
        v := lookupComponent2(cs, id);
      then
        v;

    case (DAE.T_ARRAY(dims = {dim},ty = DAE.T_COMPLEX(varLst = cs)),id)
      algorithm
        v := lookupComponent2(cs, id);
        v.ty := DAE.T_ARRAY(v.ty,{dim});
      then
        v;

    case (DAE.T_ARRAY(dims = {dim},ty = DAE.T_SUBTYPE_BASIC(varLst = cs)),id)
      algorithm
        v := lookupComponent2(cs, id);
        v.ty := DAE.T_ARRAY(v.ty,{dim});
      then
        v;

    else
      algorithm
        // Print.printBuf("- Looking up " + id + " in noncomplex type\n");
      then fail();
  end matchcontinue;
end lookupComponent;

protected function lookupInBuiltin "Since builtin types are not represented as DAE.T_COMPLEX, special care
  is needed to be able to lookup the attributes (*start* etc) in
  them.

  This is not a complete solution.  The current way of mapping the
  both the Modelica type Real and the simple type RealType to
  DAE.T_REAL is a bit problematic, since it does not make a
  difference between Real and RealType, which makes the
  translator accept things like x.start.start.start."
  input DAE.Type inType;
  input String inIdent;
  output DAE.Var outVar;
algorithm
  outVar := match (inType,inIdent)
    local
      DAE.Var v;
      list<DAE.Var> cs;
      String id;

    case (DAE.T_REAL(varLst = cs),id) /* Real */
      algorithm
        v := lookupComponent2(cs, id);
      then
        v;

    case (DAE.T_INTEGER(varLst = cs),id)
      algorithm
        v := lookupComponent2(cs, id);
      then
        v;

    case (DAE.T_STRING(varLst = cs),id)
      algorithm
        v := lookupComponent2(cs, id);
      then
        v;

    case (DAE.T_BOOL(varLst = cs),id)
      algorithm
        v := lookupComponent2(cs, id);
      then
        v;

   case (DAE.T_ENUMERATION(index = SOME(_)),"quantity")
     then DAE.TYPES_VAR("quantity", DAE.dummyAttrParam,DAE.T_STRING_DEFAULT,DAE.VALBOUND(Values.STRING(""),DAE.BINDING_FROM_DEFAULT_VALUE()),false,NONE());

    // Should be bound to the first element of DAE.T_ENUMERATION list higher up in the call chain
    case (DAE.T_ENUMERATION(index = SOME(_)),"min")
      then DAE.TYPES_VAR("min", DAE.dummyAttrParam,DAE.T_ENUMERATION(SOME(1),Absyn.IDENT(""),{"min,max"},{},{}),DAE.UNBOUND(),false,NONE());

    // Should be bound to the last element of DAE.T_ENUMERATION list higher up in the call chain
    case (DAE.T_ENUMERATION(index = SOME(_)),"max")
      then DAE.TYPES_VAR("max", DAE.dummyAttrParam,DAE.T_ENUMERATION(SOME(2),Absyn.IDENT(""),{"min,max"},{},{}),DAE.UNBOUND(),false,NONE());

    // Should be bound to the last element of DAE.T_ENUMERATION list higher up in the call chain
    case (DAE.T_ENUMERATION(index = SOME(_)),"start")
      then DAE.TYPES_VAR("start", DAE.dummyAttrParam,DAE.T_BOOL_DEFAULT,DAE.UNBOUND(),false,NONE());

    // Needs to be set to true/false higher up the call chain depending on variability of instance
    case (DAE.T_ENUMERATION(index = SOME(_)),"fixed")
      then DAE.TYPES_VAR("fixed", DAE.dummyAttrParam,DAE.T_BOOL_DEFAULT,DAE.UNBOUND(),false,NONE());
    case (DAE.T_ENUMERATION(index = SOME(_)),"enable") then DAE.TYPES_VAR("enable", DAE.dummyAttrParam,DAE.T_BOOL_DEFAULT,DAE.VALBOUND(Values.BOOL(true),DAE.BINDING_FROM_DEFAULT_VALUE()),false,NONE());
  end match;
end lookupInBuiltin;

protected function lookupComponent2 "This function finds a named Var in a list of Vars, comparing
  the name against the second argument to this function."
  input list<DAE.Var> inVarLst;
  input String inIdent;
  output DAE.Var outVar;
algorithm
  outVar := match (inVarLst,inIdent)
    local
      DAE.Var v;
      String n,m;
      list<DAE.Var> vs;

    case (((v as DAE.TYPES_VAR(name = n)) :: _),m) guard stringEq(n, m)
      then
        v;

    case ((_ :: vs),n)
      algorithm
        v := lookupComponent2(vs, n);
      then
        v;
  end match;
end lookupComponent2;

public function makeArray "This function makes an array type given a Type and an Absyn.ArrayDim"
  input DAE.Type inType;
  input Absyn.ArrayDim inArrayDim;
  output DAE.Type outType;
algorithm
  outType := match (inType,inArrayDim)
    local
      Type t;
      Integer len;
      list<Absyn.Subscript> l;
    case (t,{}) then t;
    case (t,l)
      algorithm
        len := listLength(l);
      then
        DAE.T_ARRAY(t,{DAE.DIM_INTEGER(len)});
  end match;
end makeArray;

public function liftArray "This function turns a type into an array of that type.
  If the type already is an array, another dimension is simply added."
  input DAE.Type inType;
  input DAE.Dimension inDimension;
  output DAE.Type outType;
algorithm
  outType := DAE.T_ARRAY(inType, {inDimension});
end liftArray;

public function liftArrayListDims "
  This function turns a type into an array of that type."
  input DAE.Type inType;
  input DAE.Dimensions inDimensions;
  output DAE.Type outType = inType;
algorithm
  for dim in listReverse(inDimensions) loop
    outType := DAE.T_ARRAY(outType, {dim});
  end for;
end liftArrayListDims;

public function liftTypeWithDims "
  mahge: This function turns a type into an array of that type
  by appening the new dimension at the end. "
  input DAE.Type inType;
  input DAE.Dimensions inDims;
  output DAE.Type outType;
algorithm
  if listEmpty(inDims) then
    outType := inType;
    return;
  end if;

  outType := match inType
    local
      list<DAE.Dimension> dims;
      DAE.Type ty;

    case DAE.T_ARRAY(ty=DAE.T_ARRAY())
      algorithm
        print("Can not handle this yet!!");
      then fail();

    case DAE.T_ARRAY(ty, dims) then DAE.T_ARRAY(ty, listAppend(dims, inDims));

    else DAE.T_ARRAY(inType, inDims);

  end match;
end liftTypeWithDims;

public function unliftArray "This function turns an array of a type into that type."
  input DAE.Type inType;
  output DAE.Type outType;
algorithm
  outType := match inType
    local Type ty;
    case DAE.T_ARRAY(ty = ty) then ty;
    case DAE.T_SUBTYPE_BASIC(complexType = ty) then unliftArray(ty);
    // adrpo: handle also functions returning arrays!
    case DAE.T_FUNCTION(funcResultType= ty) then unliftArray(ty);
  end match;
end unliftArray;

public function arrayElementType "This function turns an array into the element type of the array."
  input DAE.Type inType;
  output DAE.Type outType;
algorithm
  outType := match inType
    case DAE.T_ARRAY() then arrayElementType(inType.ty);

    case DAE.T_SUBTYPE_BASIC()
      then if listEmpty(TypesDump.getDimensions(inType.complexType)) then
          inType else arrayElementType(inType.complexType);

    case DAE.T_FUNCTION() then arrayElementType(inType.funcResultType);

    else inType;
  end match;
end arrayElementType;

public function setArrayElementType
  input DAE.Type inType;
  input DAE.Type inBaseType;
  output DAE.Type outType;
algorithm
  outType := match inType
    local
      DAE.Type ty;
      DAE.Dimensions dims;

    case DAE.T_ARRAY(ty, dims)
      algorithm
        ty := setArrayElementType(ty, inBaseType);
      then
        DAE.T_ARRAY(ty, dims);

    else inBaseType;

  end match;
end setArrayElementType;

public function extendsFunctionTypeArgs
 "function: extandFunctionType
  Extends function argument list adding var for element list."
  input DAE.Type inType;
  input list<DAE.Element> inElementLst;
  input list<DAE.Element> inOutputElementLst;
  input list<Boolean> inBooltLst;
  output DAE.Type outType;
protected
  Absyn.Path tysrc;
  list<DAE.FuncArg> fargs, fargs1, newfargs;
  DAE.Type rettype;
  DAE.FunctionAttributes functionAttributes;
algorithm
  DAE.T_FUNCTION(fargs,rettype,functionAttributes,tysrc) := inType;
  (fargs1, _) := List.splitOnBoolList(fargs, inBooltLst);
  newfargs := List.threadMap(inElementLst, fargs1, makeElementFarg);
  newfargs := listAppend(fargs, newfargs);
  // The type of DAE.Element.VAR seems to be wrong,
  // but the original type should be also correct
  //rettype := makeElementReturnType(inOutputElementLst);
  outType := DAE.T_FUNCTION(newfargs,rettype,functionAttributes,tysrc);
end extendsFunctionTypeArgs;

public function getNthEnumLiteral
  "Returns the n:th literal of an enumeration type."
  input DAE.Type ty;
  input Integer n;
  output DAE.Exp literalExp;
algorithm
  literalExp := match ty
    case DAE.T_ENUMERATION()
      then DAE.ENUM_LITERAL(AbsynUtil.joinPaths(ty.path, Absyn.IDENT(listGet(ty.names, n))), n);

    // Not sure if this is correct, maybe it would be more correct to
    // use the path in the ClassInf.State inside the subtype?
    case DAE.T_SUBTYPE_BASIC()
      then getNthEnumLiteral(ty.complexType, n);
  end match;
end getNthEnumLiteral;

protected function getInputVars "author: LS
  Retrieve all the input variables from a list of variables."
  input list<DAE.Var> vl;
  output list<DAE.Var> vl_1;
algorithm
  vl_1 := List.select(vl, isInputVar);
end getInputVars;

public function isInputVar
"Succeds if variable is an input variable."
  input DAE.Var inVar;
  output Boolean b;
algorithm
  b := match inVar
    local
      DAE.Attributes attr;

    case DAE.TYPES_VAR(attributes = attr)
      then isInputAttr(attr) and isPublicAttr(attr);
  end match;
end isInputVar;

public function isOutputVar
"Succeds if variable is an output variable."
  input DAE.Var inVar;
  output Boolean b;
algorithm
  b := match inVar
    local
      DAE.Attributes attr;

    case DAE.TYPES_VAR(attributes = attr)
      then isOutputAttr(attr) and isPublicAttr(attr);
  end match;
end isOutputVar;

public function isInputAttr "Returns true if the Attributes of a variable indicates
  that the variable is input."
  input DAE.Attributes inAttributes;
  output Boolean outBoolean;
algorithm
  outBoolean := match inAttributes
    case DAE.ATTR(direction = Absyn.INPUT()) then true;
    else false;
  end match;
end isInputAttr;

public function isOutputAttr "Returns true if the Attributes of a variable indicates
  that the variable is output."
  input DAE.Attributes inAttributes;
  output Boolean outBoolean;
algorithm
  outBoolean := match inAttributes
    case DAE.ATTR(direction = Absyn.OUTPUT()) then true;
    else false;
  end match;
end isOutputAttr;

public function isPublicAttr
  input DAE.Attributes inAttributes;
  output Boolean outIsPublic;
algorithm
  outIsPublic := match inAttributes
    case DAE.ATTR(visibility = SCode.PUBLIC()) then true;
    else false;
  end match;
end isPublicAttr;

public function isConstAttr
  input DAE.Attributes inAttributes;
  output Boolean outIsPublic;
algorithm
  outIsPublic := match inAttributes
    case DAE.ATTR(variability = SCode.CONST()) then true;
    else false;
  end match;
end isConstAttr;

public function isPublicVar
  input DAE.Var inVar;
  output Boolean b;
algorithm
  b := match inVar
    case DAE.TYPES_VAR() then isPublicAttr(inVar.attributes);
  end match;
end isPublicVar;

public function isConstVar
  input DAE.Var inVar;
  output Boolean b;
algorithm
  b := match inVar
    case DAE.TYPES_VAR() then isConstAttr(inVar.attributes);
  end match;
end isConstVar;

// This used in creation of record constructors to decide wether a variable should be
// part of the constructor signature or not. If a var is modifiable from outside then
// it is part of the construvtor signature.
public function isModifiableTypesVar
  input DAE.Var inVar;
  output Boolean b;
algorithm

  // protected vars are not modifiable from outside.
  if not isPublicVar(inVar) then
    if isNone(getBindingExpOptional(inVar)) then
      // TYPES_VAR has no info. For now this suffices.
      Error.addSourceMessage(Error.MISSING_BINDING_PROTECTED_RECORD_VAR, {TypesDump.getVarName(inVar)}, Absyn.dummyInfo);
    end if;

    b := false;
    return;
  end if;

  // const vars which already have binding are not modifiable from outside.
  if isConstVar(inVar) and isSome(getBindingExpOptional(inVar)) then
    b := false;
    return;
  end if;

  // otherwise modifiable
  b := true;
end isModifiableTypesVar;

public function getBindingExpOptional
  input DAE.Var inVar;
  output Option<DAE.Exp> outExp;
algorithm
  outExp := match inVar
  local
    DAE.Exp exp;
    case DAE.TYPES_VAR(binding=DAE.EQBOUND(exp=exp)) then SOME(exp);
    else NONE();
  end match;
end getBindingExpOptional;

// This should be removed. It is used in cevalScript now. cevalScript should be updated
// and this removed.
public function getBindingExp
  input DAE.Var inVar;
  input Absyn.Path inPath;
  output DAE.Exp outExp;
algorithm
  outExp := match inVar
  local
    DAE.Exp exp;
    String str;
    String name;

    case DAE.TYPES_VAR(binding=DAE.EQBOUND(exp=exp)) then exp;
    case DAE.TYPES_VAR(name=name, binding=DAE.UNBOUND())
      algorithm
        str := "Record '" + AbsynUtil.pathString(inPath) + "' member '" + name + "' has no default value and is not modifiable by a constructor function.\n";
        Error.addCompilerWarning(str);
      then
        DAE.ICONST(0);
  end match;
end getBindingExp;

protected function makeElementFarg
  "Makes a function argument list from a variable."
  input DAE.Element inElement;
  input DAE.FuncArg inFarg;
  output DAE.FuncArg farg;
algorithm
  farg := match inElement
    local
      String name;
      DAE.ComponentRef cref;

    case DAE.VAR(componentRef=cref)
      algorithm
        name := ComponentReferenceBasics.crefLastIdent(cref);
      then setFuncArgName(inFarg, name);
  end match;
end makeElementFarg;

public function isConstant
  "Returns true of c is C_CONST."
  input DAE.Const c;
  output Boolean b;
algorithm
  b := match c
    case DAE.C_CONST() then true;
    else false;
  end match;
end isConstant;

public function isParameter
  "Returns true if c is C_PARAM."
  input DAE.Const c;
  output Boolean b;
algorithm
  b := match c
    case DAE.C_PARAM() then true;
    else false;
  end match;
end isParameter;

public function isVar
  input DAE.Const inConst;
  output Boolean outIsVar;
algorithm
  outIsVar := match inConst
    case DAE.C_VAR() then true;
    else false;
  end match;
end isVar;

public function propAnyConst "author: LS
  If PROP_TUPLE, returns true if any of the flags are true"
  input DAE.Properties inProperties;
  output DAE.Const outConst;
algorithm
  outConst := matchcontinue inProperties
    local
      DAE.Const constant_,res;
      String str;
      DAE.Properties prop;
      DAE.TupleConst tconstant_;
    case DAE.PROP(constFlag = constant_) then constant_;
    case DAE.PROP_TUPLE(tupleConst = tconstant_)
      algorithm
        res := propTupleAnyConst(tconstant_);
      then
        res;
    case prop
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- prop_any_const failed: ");
        str := printPropStr(prop);
        Debug.traceln(str);
      then
        fail();
  end matchcontinue;
end propAnyConst;

protected function propTupleAnyConst "author: LS
  Helper function to prop_any_const."
  input DAE.TupleConst inTupleConst;
  output DAE.Const outConst;
algorithm
  outConst := matchcontinue inTupleConst
    local
      DAE.Const c,res;
      DAE.TupleConst first,const;
      list<DAE.TupleConst> rest;
      String str;
    case DAE.SINGLE_CONST(const = c) then c;
    case DAE.TUPLE_CONST(tupleConstLst = (first :: _))
      algorithm
        DAE.C_CONST() := propTupleAnyConst(first);
      then
        DAE.C_CONST();
    case DAE.TUPLE_CONST(tupleConstLst = (first :: {}))
      algorithm
        DAE.C_PARAM() := propTupleAnyConst(first);
      then
        DAE.C_PARAM();
    case DAE.TUPLE_CONST(tupleConstLst = (first :: {}))
      algorithm
        DAE.C_VAR() := propTupleAnyConst(first);
      then
        DAE.C_VAR();
    case DAE.TUPLE_CONST(tupleConstLst = (first :: rest))
      algorithm
        DAE.C_PARAM() := propTupleAnyConst(first);
        res := propTupleAnyConst(DAE.TUPLE_CONST(rest));
      then
        res;
    case DAE.TUPLE_CONST(tupleConstLst = (first :: rest))
      algorithm
        DAE.C_VAR() := propTupleAnyConst(first);
        res := propTupleAnyConst(DAE.TUPLE_CONST(rest));
      then
        res;
    case const
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- prop_tuple_any_const failed: ");
        str := TypesDump.printTupleConstStr(const);
        Debug.traceln(str);
      then
        fail();
  end matchcontinue;
end propTupleAnyConst;

public function isPropArray "Return true if properties contain an array type."
  input DAE.Properties p;
  output Boolean b;
protected
  Type t;
algorithm
  t := getPropType(p);
  b := isArray(t);
end isPropArray;

public function propTupleFirstProp
  "Returns the first property from a tuple's properties or fails."
  input DAE.Properties inTupleProp;
  output DAE.Properties outFirstProp;
protected
  Type ty;
  DAE.Const c;
algorithm
  DAE.PROP_TUPLE(type_ = DAE.T_TUPLE(types = ty :: _),
    tupleConst = DAE.TUPLE_CONST(tupleConstLst = DAE.SINGLE_CONST(const = c) :: _)) := inTupleProp;
  outFirstProp := DAE.PROP(ty, c);
end propTupleFirstProp;

public function getPropType "author: LS
  Return the Type from Properties."
  input DAE.Properties inProperties;
  output DAE.Type outType;
algorithm
  outType := match inProperties
    case DAE.PROP() then inProperties.type_;
    case DAE.PROP_TUPLE() then inProperties.type_;
  end match;
end getPropType;

public function simplifyType
"@author: adrpo
  simplifies the given type, to be used in an expression or component reference"
  input DAE.Type inType;
  output DAE.Type outExpType;
algorithm
  outExpType := matchcontinue inType
    local
      String str;
      Type t;
      DAE.Type t_1;
      DAE.Dimensions dims;
      list<DAE.Type> tys;
      list<DAE.Var> varLst;
      ClassInf.State CIS;
      DAE.EqualityConstraint ec;

    case DAE.T_FUNCTION() then DAE.T_FUNCTION_REFERENCE_VAR(inType);

    case DAE.T_METAPOLYMORPHIC() then inType;
    case DAE.T_UNKNOWN() then DAE.T_UNKNOWN_DEFAULT;
    case DAE.T_ANYTYPE() then DAE.T_UNKNOWN_DEFAULT;

    case t as DAE.T_ARRAY()
      algorithm
        (t,dims) := TypesDump.flattenArrayType(t);
        t_1 := simplifyType(t);
      then
        DAE.T_ARRAY(t_1,dims);

    // do NOT simplify out equality constraint
    case DAE.T_SUBTYPE_BASIC(equalityConstraint = SOME(_)) then inType;
    case DAE.T_SUBTYPE_BASIC(complexType = t) then simplifyType(t);

    case DAE.T_INTEGER() then DAE.T_INTEGER_DEFAULT;
    case DAE.T_REAL() then DAE.T_REAL_DEFAULT;
    case DAE.T_BOOL() then DAE.T_BOOL_DEFAULT;
    // BTH watch out: Due to simplification some type info is lost here
    case DAE.T_CLOCK() then DAE.T_CLOCK_DEFAULT;
    case DAE.T_STRING() then DAE.T_STRING_DEFAULT;
    case DAE.T_NORETCALL() then DAE.T_NORETCALL_DEFAULT;
    case DAE.T_TUPLE(types = tys)
      algorithm
        tys := List.map(tys, simplifyType);
      then DAE.T_TUPLE(tys, inType.names);

    case DAE.T_ENUMERATION() then inType;

    // do this for records too, otherwise:
    // frame.R = Modelica.Mechanics.MultiBody.Frames.Orientation({const_matrix);
    // does not get expanded into the component equations.
    case DAE.T_COMPLEX(CIS as ClassInf.RECORD(), varLst, ec)
      algorithm
        varLst := list(simplifyVar(v) for v in varLst);
      then
        DAE.T_COMPLEX(CIS, varLst, ec);

    // otherwise just return the same!
    case DAE.T_COMPLEX() then inType;

    case DAE.T_METABOXED(ty = t)
      algorithm
        t_1 := simplifyType(t);
      then DAE.T_METABOXED(t_1);

    // This is the case when the type is currently UNTYPED
    case _
      algorithm
        /*
        print(" untyped ");
        print(TypesDump.unparseType(inType));
        print("\n");
        */
      then DAE.T_UNKNOWN_DEFAULT;

    else
      algorithm
        str := "Types.simplifyType failed for: " + TypesDump.unparseType(inType);
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then fail();
  end matchcontinue;
end simplifyType;

protected function simplifyVar
  input DAE.Var inVar;
  output DAE.Var outVar = inVar;
algorithm
  outVar := match outVar
    case DAE.TYPES_VAR()
      algorithm
        outVar.ty := simplifyType(outVar.ty);
      then
        outVar;
  end match;
end simplifyVar;

public function complicateType
  "Does the opposite of simplifyType, as far as it's possible."
  input DAE.Type inType;
  output DAE.Type outType = inType;
algorithm
  outType := match outType
    local
      DAE.Type ty;
      list<DAE.Dimension> dims;

    case DAE.T_ARRAY(dims = _ :: _)
      algorithm
        (ty, dims) := TypesDump.flattenArrayType(outType);
      then
        liftArrayListDims(ty, dims);

    case DAE.T_FUNCTION_REFERENCE_VAR() then outType.functionType;
    case DAE.T_TUPLE()
      algorithm
        outType.types := list(complicateType(t) for t in outType.types);
      then
        outType;

    case DAE.T_COMPLEX()
      algorithm
        if isRecord(inType) then
          outType.varLst := list(complicateVar(v) for v in outType.varLst);
        end if;
      then
        outType;

    case DAE.T_METABOXED()
      algorithm
        outType.ty := complicateType(outType.ty);
      then
        outType;

    else outType;
  end match;
end complicateType;

protected function complicateVar
  input DAE.Var inVar;
  output DAE.Var outVar = inVar;
algorithm
  outVar := match outVar
    case DAE.TYPES_VAR()
      algorithm
        outVar.ty := complicateType(outVar.ty);
      then
        outVar;
  end match;
end complicateVar;

public function matchProp
"This is basically a wrapper aroune matchType.
  It matches an expression with properties with another set of properties.
  If necessary, the expression is modified to match.
  The only relevant property is the type."
  input DAE.Exp inExp;
  input DAE.Properties inActualType;
  input DAE.Properties inExpectedType;
  input Boolean printFailtrace;
  output DAE.Exp outExp;
  output DAE.Properties outProperties;
algorithm
  (outExp,outProperties) := matchcontinue (inExp, inActualType, inExpectedType, printFailtrace)
    local
      DAE.Exp e_1,e;
      Type t_1,gt,et;
      Const c,c1,c2,c_1;
      TupleConst tc,tc1,tc2;
      Properties prop;
    case (e,DAE.PROP(type_ = gt,constFlag = c1),DAE.PROP(type_ = et,constFlag = c2),_)
      algorithm
        (e_1,t_1) := matchType(e, gt, et, printFailtrace);
        c := constAnd(c1, c2);
      then
        (e_1,DAE.PROP(t_1,c));
    case (e,DAE.PROP_TUPLE(type_ = gt,tupleConst = tc1),DAE.PROP_TUPLE(type_ = et,tupleConst = tc2),_)
      algorithm
        (e_1,t_1) := matchType(e, gt, et, printFailtrace);
        tc := constTupleAnd(tc1, tc2);
      then
        (e_1,DAE.PROP_TUPLE(t_1,tc));

    // a single value where a tuple is expected: use the first tuple element
    case (e,DAE.PROP(type_ = gt),DAE.PROP_TUPLE(),_)
      algorithm
        prop := propTupleFirstProp(inExpectedType);
        (e_1, prop) := matchProp(e, inActualType, prop, printFailtrace);
        gt := simplifyType(gt);
        e_1 := DAE.TSUB(e_1, 1, gt);
      then
        (e_1, prop);

    case (e,DAE.PROP_TUPLE(),DAE.PROP(),_)
      algorithm
        prop as DAE.PROP(type_ = gt) := propTupleFirstProp(inActualType);
        (e_1, prop) := matchProp(e, prop, inExpectedType, printFailtrace);
        gt := simplifyType(gt);
        e_1 := DAE.TSUB(e_1, 1, gt);
      then
        (e_1, prop);

    case(e, _, _, true)
      algorithm
        // activate on -d=types flag
        true := Flags.isSet(Flags.TYPES);
        Debug.traceln("- Types.matchProp failed on exp: " + ExpressionBasics.printExpStr(e));
        Debug.traceln(printPropStr(inActualType) + " != ");
        Debug.traceln(printPropStr(inExpectedType));
      then fail();
  end matchcontinue;
end matchProp;

public function matchTypeTuple
"Transforms a list of expressions and types into a list of expressions
of the expected types."
  input list<DAE.Exp> inExp1;
  input list<DAE.Type> inTypeLst2;
  input list<DAE.Type> inTypeLst3;
  input Boolean printFailtrace;
  output list<DAE.Exp> outExp;
  output list<DAE.Type> outTypeLst;
algorithm
  (outExp,outTypeLst):=
  matchcontinue (inExp1,inTypeLst2,inTypeLst3,printFailtrace)
    local
      DAE.Exp e,e_1;
      list<DAE.Exp> rest, e_2;
      Type tp,t1,t2;
      list<DAE.Type> res,ts1,ts2;
    case ({},{},{},_) then ({},{});
    case (e::rest,(t1 :: ts1),(t2 :: ts2),_)
      algorithm
        (e_1,tp) := matchType(e,t1,t2,printFailtrace);
        (e_2,res) := matchTypeTuple(rest,ts1,ts2,printFailtrace);
      then
        (e_1::e_2,(tp :: res));
    case (_,(t1 :: _),(t2 :: _),true)
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Types.matchTypeTuple failed:"+TypesDump.unparseType(t1)+" "+TypesDump.unparseType(t2)+"\n");
      then
        fail();
  end matchcontinue;
end matchTypeTuple;

public function unflattenArrayType
"transforms T_ARRAY(a::b::c) to T_ARRAY(a, T_ARRAY(b, T_ARRAY(c)))
 Always call it with "
  input DAE.Type inTy;
  output DAE.Type outTy;
algorithm
  outTy := unflattenArrayType2(inTy, false);
end unflattenArrayType;

protected function unflattenArrayType2
"transforms T_ARRAY(a::b::c) to T_ARRAY(a, T_ARRAY(b, T_ARRAY(c)))
 Always call it with "
  input DAE.Type inTy;
  input Boolean last;
  output DAE.Type outTy;
algorithm
  outTy := matchcontinue(inTy, last)
    local
      DAE.Type ty, t;
      DAE.Dimensions dims;
      DAE.Dimension dim;
      ClassInf.State ci;
      list<DAE.Var> vl;
      EqualityConstraint eqc;

    // subtype basic crap
    case (DAE.T_SUBTYPE_BASIC(ci, vl, ty, eqc), _)
      algorithm
        ty := unflattenArrayType(ty);
      then DAE.T_SUBTYPE_BASIC(ci, vl, ty, eqc);

    // already in the way we want it
    case (DAE.T_ARRAY(t, {dim}), _)
      algorithm
        t := unflattenArrayType(t);
      then DAE.T_ARRAY(t, {dim});

    // we might get here via true!
    case (DAE.T_ARRAY(t, {}), true)
      then unflattenArrayType(t);

    // the usual case
    case (DAE.T_ARRAY(t, dim::dims), _)
      algorithm
        ty := unflattenArrayType2(DAE.T_ARRAY(t, dims), true);
        ty := DAE.T_ARRAY(ty, {dim});
      then ty;

    case (ty, false) then ty;
  end matchcontinue;
end unflattenArrayType2;

protected function typeConvert
"This functions converts the expression in the first argument to
  the type specified in the third argument.  The current type of the
  expression is given in the second argument.
  If no type conversion is possible, this function fails."
  input DAE.Exp inExp1;
  input DAE.Type actual;
  input DAE.Type expected;
  input Boolean printFailtrace;
  output DAE.Exp outExp;
  output DAE.Type outType;
algorithm
  (outExp,outType):=
  matchcontinue (inExp1, actual, expected)
    local
      list<DAE.Exp> elist_1,elist,inputs;
      DAE.Type at,t;
      Boolean sc, a;
      Integer nmax, oi;
      DAE.Dimension dim1, dim2, dim11, dim22;
      DAE.Dimensions dims;
      Type ty1,ty2,t1,t2,t_1,t_2,ty0,ty;
      DAE.Exp begin_1,step_1,stop_1,begin,step,stop,e_1,e,exp;
      list<list<DAE.Exp>> ell_1,ell,elist_big;
      list<DAE.Type> tys_1,tys1,tys2;
      String name;
      list<String> l;
      list<DAE.Var> v;
      Absyn.Path path,path1,path2;
      list<Absyn.Path> pathList;
      DAE.ComponentRef cref;
      list<DAE.ComponentRef> crefList;
      list<DAE.Type> expTypes;
      DAE.Type et,ety1;
      list<DAE.Element> localDecls;
      list<DAE.Var> els1,els2;
      Absyn.Path p1,p2,tp;
      list<list<String>> aliases;

    // For the types that cannot be type-converted, but may be subtypes of another type
    case (e, ty1, ty2)
      algorithm
        true := subtype(ty1,ty2);
      then (e, ty2);

    // if we expect notTuple and we get Tuple do DAE.TSUB(e, 1)
    // we try subtype of the first tuple element with the other type!
    case (e, DAE.T_TUPLE(types = ty1::_), ty2)
      algorithm
        false := isTuple(ty2);
        true := subtype(ty1, ty2);
        e := DAE.TSUB(e, 1, ty2);
        ty := ty2;
      then
        (e, ty);

    // try dims as list T_ARRAY(a::b::c)
    case (e, DAE.T_ARRAY(dims = _::_::_), ty2)
      algorithm
         ty1 := unflattenArrayType(actual);
         ty2 := unflattenArrayType(ty2);
         (e, ty) := typeConvert(e, ty1, ty2, printFailtrace);
      then
        (e, ty);

    // try dims as list T_ARRAY(a::b::c)
    case (e, ty1, DAE.T_ARRAY(dims = _::_::_))
      algorithm
         ty1 := unflattenArrayType(ty1);
         ty2 := unflattenArrayType(expected);
         (e, ty) := typeConvert(e, ty1, ty2, printFailtrace);
      then
        (e, ty);

    // Array expressions: expression dimension [dim1], expected dimension [dim2]
    case (DAE.ARRAY(array = elist), DAE.T_ARRAY(dims = {dim1},ty = ty1), ty0 as DAE.T_ARRAY(dims = {dim2},ty = ty2))
      algorithm
        true := Expression.dimensionsKnownAndEqual(dim1, dim2);
        elist_1 := typeConvertArray(elist,ty1,ty2,printFailtrace);
        at := simplifyType(ty0);
        a := isArray(ty2);
        sc := boolNot(a);
      then
        (DAE.ARRAY(at,sc,elist_1),DAE.T_ARRAY(ty2, {dim1}));

    // Array expressions: expression dimension [:], expected dimension [dim2]
    /* ARRAYS HAVE KNOWN DIMENSIONS. WHO WROTE THIS :(
    case (DAE.ARRAY(array = elist),
          (DAE.T_ARRAY(dims = {DAE.DIM_UNKNOWN()},ty = ty1),_),
          ty0 as (DAE.T_ARRAY(dims = {dim2},ty = ty2),p2),
          printFailtrace)
      algorithm
        true = Expression.dimensionKnown(dim2);
        elist_1 = typeConvertArray(elist,ty1,ty2,printFailtrace);
        at = simplifyType(ty0);
        a = isArray(ty2);
        sc = boolNot(a);
      then
        (DAE.ARRAY(at,sc,elist_1),(DAE.T_ARRAY(DAE.DIM_UNKNOWN(),ty2),p2));
        */

    // Array expressions: expression dimension [dim1], expected dimension [:]
    case (DAE.ARRAY(array = elist), DAE.T_ARRAY(dims = {dim1},ty = ty1), DAE.T_ARRAY(dims = {DAE.DIM_UNKNOWN()}, ty = ty2))
      algorithm
        true := Expression.dimensionKnown(dim1);
        elist_1 := typeConvertArray(elist,ty1,ty2,printFailtrace);
        dims := Expression.arrayDimension(simplifyType(ty1));
        a := isArray(ty2);
        sc := boolNot(a);
        dims := dim1 :: dims;
        ty2 := arrayElementType(ty2);
        ety1 := simplifyType(ty2);
        ty2 := liftArrayListDims(ty2, dims);
        //TODO: Verify correctness of return value.
      then
        (DAE.ARRAY(DAE.T_ARRAY(ety1, dims),sc,elist_1), ty2);

    // Full range expressions, e.g. 1:2:10
    case (DAE.RANGE(start = begin,step = SOME(step),stop = stop), DAE.T_ARRAY(dims = {dim1},ty = ty1), DAE.T_ARRAY(dims = {dim2}, ty = ty2))
      algorithm
        true := Expression.dimensionsKnownAndEqual(dim1, dim2);
        (begin_1,_) := typeConvert(begin, ty1, ty2, printFailtrace);
        (step_1,_) := typeConvert(step, ty1, ty2, printFailtrace);
        (stop_1,_) := typeConvert(stop, ty1, ty2, printFailtrace);
        at := simplifyType(DAE.T_ARRAY(ty2, {dim1}));
      then
        (DAE.RANGE(at,begin_1,SOME(step_1),stop_1), DAE.T_ARRAY(ty2, {dim1}));

    // Range expressions, e.g. 1:10
    case (DAE.RANGE(start = begin,step = NONE(),stop = stop), DAE.T_ARRAY(dims = {dim1}, ty = ty1), DAE.T_ARRAY(dims = {dim2}, ty = ty2))
      algorithm
        true := Expression.dimensionsKnownAndEqual(dim1, dim2);
        (begin_1,_) := typeConvert(begin, ty1, ty2, printFailtrace);
        (stop_1,_) := typeConvert(stop, ty1, ty2, printFailtrace);
        at := simplifyType(DAE.T_ARRAY(ty2, {dim1}));
      then
        (DAE.RANGE(at,begin_1,NONE(),stop_1), DAE.T_ARRAY(ty2, {dim1}));

    // Matrix expressions: expression dimension [dim1,dim11], expected dimension [dim2,dim22]
    case (DAE.MATRIX(integer = nmax,matrix = ell), DAE.T_ARRAY(dims = {dim1},ty = DAE.T_ARRAY(dims = {dim11},ty = t1)), ty0 as DAE.T_ARRAY(dims = {dim2},ty = DAE.T_ARRAY(dims = {dim22},ty = t2)))
      algorithm
        true := Expression.dimensionsKnownAndEqual(dim1, dim2);
        true := Expression.dimensionsKnownAndEqual(dim11, dim22);
        ell_1 := typeConvertMatrix(ell,t1,t2,printFailtrace);
        at := simplifyType(ty0);
      then
        (DAE.MATRIX(at,nmax,ell_1),DAE.T_ARRAY(DAE.T_ARRAY(t2,{dim11}),{dim1}));

    // Matrix expressions: expression dimension [dim1,dim11] expected dimension [:,dim22]
    case (DAE.MATRIX(integer = nmax,matrix = ell), DAE.T_ARRAY(dims = {dim1},ty = DAE.T_ARRAY(dims = {dim11},ty = t1)), DAE.T_ARRAY(dims = {dim2},ty = DAE.T_ARRAY(dims = {dim22},ty = t2)))
          guard not Expression.dimensionKnown(dim2)
      algorithm
        true := Expression.dimensionsKnownAndEqual(dim11, dim22);
        ell_1 := typeConvertMatrix(ell,t1,t2,printFailtrace);
        ty := DAE.T_ARRAY(DAE.T_ARRAY(t2,{dim11}),{dim1});
        at := simplifyType(ty);
      then
        (DAE.MATRIX(at,nmax,ell_1),ty);

    // Arbitrary expressions, expression dimension [dim1], expected dimension [dim2]
    case (e, DAE.T_ARRAY(dims = {dim1},ty = ty1), DAE.T_ARRAY(dims = {dim2},ty = ty2))
      algorithm
        true := Expression.dimensionsKnownAndEqual(dim1, dim2);
        (e_1,t_1) := typeConvert(e, ty1, ty2, printFailtrace);
        e_1 := liftExpType(e_1,dim1);
        t_2 := DAE.T_ARRAY(t_1,{dim2});
      then
        (e_1,t_2);

    // Arbitrary expressions,  expression dimension [:],  expected dimension [dim2]
    case (e, DAE.T_ARRAY(dims = {DAE.DIM_UNKNOWN()},ty = ty1), DAE.T_ARRAY(dims = {_},ty = ty2))
      algorithm
        (e_1,t_1) := typeConvert(e, ty1, ty2, printFailtrace);
        e_1 := liftExpType(e_1,DAE.DIM_UNKNOWN());
      then
        (e_1,DAE.T_ARRAY(t_1,{DAE.DIM_UNKNOWN()}));

    // Arbitrary expression, expression dimension [dim1] expected dimension [:]
    case (e, DAE.T_ARRAY(dims = {dim1},ty = ty1), DAE.T_ARRAY(dims = {DAE.DIM_UNKNOWN()},ty = ty2))
      algorithm
        (e_1,t_1) := typeConvert(e, ty1, ty2, printFailtrace);
        e_1 := liftExpType(e_1,dim1);
      then
        (e_1,DAE.T_ARRAY(t_1,{dim1}));

    // Arbitrary expressions, expression dimension [:] expected dimension [:]
    case (e, DAE.T_ARRAY(dims = {dim1},ty = ty1), DAE.T_ARRAY(dims = {dim2},ty = ty2))
      algorithm
        false := Expression.dimensionKnown(dim1);
        false := Expression.dimensionKnown(dim2);
        (e_1,t_1) := typeConvert(e, ty1, ty2, printFailtrace);
        e_1 := liftExpType(e_1,DAE.DIM_UNKNOWN());
      then
        (e_1,DAE.T_ARRAY(t_1,{DAE.DIM_UNKNOWN()}));

    // Tuple
    case (DAE.TUPLE(PR = elist), DAE.T_TUPLE(types = tys1), DAE.T_TUPLE(types = tys2))
      algorithm
        (elist_1,tys_1) := typeConvertList(elist, tys1, tys2, printFailtrace);
      then
        (DAE.TUPLE(elist_1),DAE.T_TUPLE(tys_1,expected.names));

    // Implicit conversion from Integer to Real
    case (e, DAE.T_INTEGER(), DAE.T_REAL())
      then
        (DAE.CAST(DAE.T_REAL_DEFAULT,e),expected);

    // Complex type inheriting primitive type
    case (e, DAE.T_SUBTYPE_BASIC(complexType = t1), t2) algorithm
      (e_1,t_1) := typeConvert(e,t1,t2,printFailtrace);
    then (e_1,t_1);
    case (e, t1, DAE.T_SUBTYPE_BASIC(complexType = t2)) algorithm
      (e_1,t_1) := typeConvert(e,t1,t2,printFailtrace);
    then (e_1,t_1);

    // Complex types (records) that need a cast
    case (e, DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(p1),varLst = els1), t2 as DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(p2),varLst = els2))
      algorithm
        false := AbsynUtil.pathEqual(p1,p2) "We need to add a cast from one record to another";
        true := Flags.isSet(Flags.ALLOW_RECORD_TOO_MANY_FIELDS) or (listLength(els1) == listLength(els2));
        true := subtypeVarlist(els1, els2);
        e := DAE.CAST(t2, e);
      then (e, t2);

    // The automatic type conversion will convert any array that can be
    // const-eval'ed to an DAE.ARRAY or DAE.MATRIX into a list of the same
    // type. The reason is that the syntax for the array and list constructor
    // is the same. However, the compiler can't distinguish between the two
    // cases below because a is expanded earlier in the compilation process:
    //   Integer[3] a;
    //   someListFunction(a); // Is expanded to the line below
    //   someListFunction({a[1],a[2],a[3]});
    //   / sjoelund 2009-08-13
    case (e, t1 as DAE.T_INTEGER(), DAE.T_METABOXED(ty = t2))
      algorithm
        (e,t1) := matchType(e,t1,unboxedType(t2),printFailtrace);
        t2 := DAE.T_METABOXED(t1);
        e := Expression.boxExp(e);
      then (e,t2);

    case (e, t1 as DAE.T_BOOL(), DAE.T_METABOXED(ty = t2))
      algorithm
        (e,t1) := matchType(e,t1,unboxedType(t2),printFailtrace);
        t2 := DAE.T_METABOXED(t1);
        e := Expression.boxExp(e);
      then (e,t2);

    case (e, t1 as DAE.T_REAL(), DAE.T_METABOXED(ty = t2))
      algorithm
        (e,t1) := matchType(e,t1,unboxedType(t2),printFailtrace);
        t2 := DAE.T_METABOXED(t1);
        e := Expression.boxExp(e);
      then (e,t2);

    case (e, t1 as DAE.T_ENUMERATION(), DAE.T_METABOXED(ty = t2))
      algorithm
        (e, t1) := matchType(e, t1, unboxedType(t2), printFailtrace);
        t2 := DAE.T_METABOXED(t1);
        e := Expression.boxExp(e);
      then
        (e, t2);

    case (e, t1 as DAE.T_ARRAY(), DAE.T_METABOXED(ty = t2))
      algorithm
        (e, t1) := matchType(e, t1, unboxedType(t2), printFailtrace);
        t2 := DAE.T_METABOXED(t1);
        e := Expression.boxExp(e);
      then
        (e, t2);

    case (DAE.CALL(path = path1, expLst = elist), t1 as DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(path2), varLst = v), DAE.T_METABOXED(ty = t2))
      algorithm
        true := subtype(t1,t2);
        true := AbsynUtil.pathEqual(path1, path2);
        t2 := DAE.T_METABOXED(t1);
        l := List.map(v, TypesDump.getVarName);
        tys1 := List.map(v, getVarType);
        tys2 := List.map(tys1, boxIfUnboxedType);
        (elist,_) := matchTypeTuple(elist, tys1, tys2, printFailtrace);
        e_1 := DAE.METARECORDCALL(path1, elist, l, -1, {});
      then (e_1,t2);

    case (DAE.RECORD(path = path1, exps = elist), t1 as DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(path2), varLst = v), DAE.T_METABOXED(ty = t2))
      algorithm
        true := subtype(t1,t2);
        true := AbsynUtil.pathEqual(path1, path2);
        t2 := DAE.T_METABOXED(t1);
        l := List.map(v, TypesDump.getVarName);
        tys1 := List.map(v, getVarType);
        tys2 := List.map(tys1, boxIfUnboxedType);
        (elist,_) := matchTypeTuple(elist, tys1, tys2, printFailtrace);
        e_1 := DAE.METARECORDCALL(path1, elist, l, -1, {});
      then (e_1,t2);

    case (DAE.CREF(cref,_), t1 as DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(path), varLst = v), DAE.T_METABOXED(ty = t2))
      algorithm
        true := subtype(t1,t2);
        t2 := DAE.T_METABOXED(t1);
        l := List.map(v, TypesDump.getVarName);
        tys1 := List.map(v, getVarType);
        tys2 := List.map(tys1, boxIfUnboxedType);
        expTypes := List.map(tys1, simplifyType);
        pathList := List.map(l, AbsynUtil.makeIdentPathFromString);
        crefList := List.map(pathList, ComponentReference.pathToCref);
        crefList := List.map1r(crefList, ComponentReference.joinCrefs, cref);
        elist := List.threadMap(crefList, expTypes, Expression.makeCrefExp);
        (elist,_) := matchTypeTuple(elist, tys1, tys2, printFailtrace);
        e_1 := DAE.METARECORDCALL(path, elist, l, -1, {});
      then (e_1,t2);

    case (e, DAE.T_COMPLEX(complexClassType = ClassInf.RECORD()), DAE.T_METABOXED())
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Not yet implemented: Converting record into boxed records: "+ExpressionBasics.printExpStr(e)+"\n");
      then
        fail();

    case (DAE.BOX(e), DAE.T_METABOXED(ty = t1), t2)
      algorithm
        true := subtype(t1,t2);
        (e_1,t2) := matchType(e,t1,t2,printFailtrace);
      then (e_1,t2);

    case (e, DAE.T_METABOXED(ty = t1), t2 as DAE.T_INTEGER())
      algorithm
        true := subtype(t1,t2);
        matchType(e,t1,t2,printFailtrace);
        t := simplifyType(t2);
      then (DAE.UNBOX(e,t),t2);

    case (e, DAE.T_METABOXED(ty = t1), t2 as DAE.T_REAL())
      algorithm
        true := subtype(t1,t2);
        matchType(e,t1,t2,printFailtrace);
        t := simplifyType(t2);
      then (DAE.UNBOX(e,t),t2);

    case (e, DAE.T_METABOXED(ty = t1), t2 as DAE.T_BOOL())
      algorithm
        true := subtype(t1,t2);
        matchType(e,t1,t2,printFailtrace);
        t := simplifyType(t2);
      then (DAE.UNBOX(e,t),t2);

    case (e, DAE.T_METABOXED(ty = t1), t2 as DAE.T_ENUMERATION())
      algorithm
        true := subtype(t1, t2);
        matchType(e, t1, t2, printFailtrace);
        t := simplifyType(t2);
      then
        (DAE.UNBOX(e, t), t2);

    case (e, DAE.T_METABOXED(ty = t1), t2 as DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(_)))
      algorithm
        true := subtype(t1,t2);
        (e_1,_) := matchType(e,t1,t2,printFailtrace);
        t := simplifyType(t2);
      then
        (DAE.CALL(Absyn.IDENT("mmc_unbox_record"),{e_1},DAE.CALL_ATTR(t,false,true,false,false,DAE.NO_INLINE(),DAE.NO_TAIL(),DAE.NoReturn.RETURNS)),t2);

  end matchcontinue;
end typeConvert;

protected function liftExpType "help function to typeConvert. Changes the DAE.Type stored
in expression (which is typically a CAST) by adding a dimension to it, making it into an array
type."
 input DAE.Exp ie;
 input DAE.Dimension dim;
 output DAE.Exp res;
algorithm
  res := match ie
    local DAE.Type ty,ty1; DAE.Exp e;
    case DAE.CAST(ty,e)
      algorithm
        ty1 := Expression.liftArrayR(ty,dim);
      then DAE.CAST(ty1,e);

    case e then e;
  end match;
end liftExpType;

public function typeConvertArray
  "Calls typeConvert on a list of expressions."
  input list<DAE.Exp> inArray;
  input DAE.Type inActualType;
  input DAE.Type inExpectedType;
  input Boolean inPrintFailtrace;
  output list<DAE.Exp> outArray;
algorithm
  outArray := match inArray
    local
      DAE.Exp e;
      list<DAE.Exp> expl;

    // Empty array. Create a dummy expression and try to type convert that, to
    // make sure that empty arrays are type checked.
    case {}
      algorithm
        e := makeDummyExpFromType(inActualType);
        typeConvert(e, inActualType, inExpectedType, inPrintFailtrace);
      then
        {};

    else
      algorithm
        expl := List.map_2(inArray, function typeConvert(actual = inActualType, expected = inExpectedType, printFailtrace = inPrintFailtrace));
      then
        expl;

  end match;
end typeConvertArray;

protected function typeConvertMatrix "
  Helper function to type_convert. Handles matrix expressions.
"
  input list<list<DAE.Exp>> inMatrix;
  input DAE.Type inActualType;
  input DAE.Type inExpectedType;
  input Boolean printFailtrace;
  output list<list<DAE.Exp>> outMatrix;
algorithm
  outMatrix := List.map3(inMatrix, typeConvertArray, inActualType,
    inExpectedType, printFailtrace);
end typeConvertMatrix;

protected function typeConvertList "
  Helper function to type_convert.
"
  input list<DAE.Exp> inExpExpLst1;
  input list<DAE.Type> inTypeLst2;
  input list<DAE.Type> inTypeLst3;
  input Boolean printFailtrace;
  output list<DAE.Exp> outExpExpLst;
  output list<DAE.Type> outTypeLst;
algorithm
  (outExpExpLst,outTypeLst):=
  match (inExpExpLst1, inTypeLst2, inTypeLst3)
    local
      list<DAE.Exp> rest_1,rest;
      list<DAE.Type> tyrest_1,ty1rest,ty2rest;
      DAE.Exp first_1,first;
      Type ty_1,ty1,ty2;
    case ({}, _, _) then ({},{});
    case ((first :: rest), (ty1 :: ty1rest), (ty2 :: ty2rest))
      algorithm
        (rest_1,tyrest_1) := typeConvertList(rest, ty1rest, ty2rest,printFailtrace);
        (first_1,ty_1) := typeConvert(first, ty1, ty2, printFailtrace);
      then
        ((first_1 :: rest_1),(ty_1 :: tyrest_1));
  end match;
end typeConvertList;

public function constAnd "Returns the *and* operator of two Consts.
  I.e. C_CONST iff. both are C_CONST,
       C_PARAM iff both are C_PARAM (or one of them C_CONST),
       V_VAR otherwise."
  input DAE.Const inConst1;
  input DAE.Const inConst2;
  output DAE.Const outConst;
algorithm
  outConst := match(inConst1,inConst2)
    case (DAE.C_CONST(),DAE.C_CONST()) then DAE.C_CONST();
    case (DAE.C_CONST(),DAE.C_PARAM()) then DAE.C_PARAM();
    case (DAE.C_PARAM(),DAE.C_CONST()) then DAE.C_PARAM();
    case (DAE.C_PARAM(),DAE.C_PARAM()) then DAE.C_PARAM();
    case (DAE.C_UNKNOWN(), _) then DAE.C_UNKNOWN();
    case (_, DAE.C_UNKNOWN()) then DAE.C_UNKNOWN();
    else DAE.C_VAR();
  end match;
end constAnd;

protected function constTupleAnd "Returns the *and* operator of two TupleConsts
  For now, returns first tuple."
  input DAE.TupleConst inTupleConst1;
  input DAE.TupleConst inTupleConst2;
  output DAE.TupleConst outTupleConst;
algorithm
  outTupleConst := match inTupleConst1
    local TupleConst c1;
    case c1 then c1;
  end match;
end constTupleAnd;

public function boolConst "author: PA
  Creates a Const value from a bool.
  if true, C_CONST,
  if false C_VAR
  There is no way to create a C_PARAM using this function."
  input Boolean inBoolean;
  output DAE.Const outConst;
algorithm
  outConst := match inBoolean
    case false then DAE.C_VAR();
    case true then DAE.C_CONST();
  end match;
end boolConst;

public function printPropStr "Print the properties to a string."
  input DAE.Properties inProperties;
  output String outString;
algorithm
  outString := match inProperties
    local
      String ty_str,const_str,res;
      DAE.Type ty;
      DAE.Const const;
      DAE.TupleConst tconst;
    case DAE.PROP(type_ = ty,constFlag = const)
      algorithm
        ty_str := TypesDump.unparseType(ty);
        const_str := TypesDump.printConstStr(const);
        res := stringAppendList({"DAE.PROP(",ty_str,", ",const_str,")"});
      then
        res;
    case DAE.PROP_TUPLE(type_ = ty,tupleConst = tconst)
      algorithm
        ty_str := TypesDump.unparseType(ty);
        const_str := TypesDump.printTupleConstStr(tconst);
        res := stringAppendList({"DAE.PROP_TUPLE(",ty_str,", ",const_str,")"});
      then
        res;
  end match;
end printPropStr;

public function getAllExps "This function goes through the Type structure and finds all the
  expressions and returns them in a list"
  input DAE.Type inType;
  output list<DAE.Exp> outExpExpLst;
algorithm
  outExpExpLst := getAllExpsTt(inType);
end getAllExps;

protected function getAllExpsTt "This function goes through the TType structure and finds all the
  expressions and returns them in a list"
  input DAE.Type inType;
  output list<DAE.Exp> outExpExpLst;
algorithm
  outExpExpLst := matchcontinue inType
    local
      list<DAE.Exp> exps,tyexps;
      list<DAE.Var> vars, attrs;
      Type ty;
      list<DAE.Type> tys;
      list<list<DAE.Exp>> explists,explist;
      list<DAE.FuncArg> fargs;
      Type tty;
      String str;

    case DAE.T_INTEGER(varLst = vars) then getAllExpsVars(vars);
    case DAE.T_REAL(varLst = vars)    then getAllExpsVars(vars);
    case DAE.T_STRING(varLst = vars)  then getAllExpsVars(vars);
    case DAE.T_BOOL(varLst = vars)    then getAllExpsVars(vars);
    // BTH return empty list for clock since it doesn't have attributes
    case DAE.T_CLOCK() then {};
    case DAE.T_ENUMERATION(literalVarLst = vars, attributeLst = attrs)
      algorithm
        exps := getAllExpsVars(vars);
        tyexps := getAllExpsVars(attrs);
        exps := listAppend(tyexps, exps);
      then
        exps;
    case DAE.T_ARRAY(ty = ty) then getAllExps(ty);

    case DAE.T_COMPLEX(varLst = vars) then getAllExpsVars(vars);
    case DAE.T_SUBTYPE_BASIC(varLst = vars) then getAllExpsVars(vars);

    case DAE.T_FUNCTION(funcArg = fargs,funcResultType = ty)
      algorithm
        explists := List.mapMap(fargs, funcArgType, getAllExps);
        tyexps := getAllExps(ty);
        exps := List.flatten((tyexps :: explists));
      then
        exps;

    case DAE.T_TUPLE(types = tys)
      algorithm
        explist := List.map(tys, getAllExps);
        exps := List.flatten(explist);
      then
        exps;

    case DAE.T_METABOXED(ty = ty)          then getAllExps(ty);
    case DAE.T_METAPOLYMORPHIC() then {};

    case DAE.T_UNKNOWN() then {};
    case DAE.T_NORETCALL() then {};

    case tty
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        str := TypesDump.unparseType(tty);
        Debug.traceln("-- Types.getAllExpsTt failed " + str);
      then
        fail();
  end matchcontinue;
end getAllExpsTt;

protected function getAllExpsVars "Helper function to getAllExpsTt."
  input list<DAE.Var> vars;
  output list<DAE.Exp> exps;
protected
  list<list<DAE.Exp>> explist;
algorithm
  explist := List.map(vars, getAllExpsVar);
  exps := List.flatten(explist);
end getAllExpsVars;

protected function getAllExpsVar "Helper function to getAllExpsVars."
  input DAE.Var inVar;
  output list<DAE.Exp> outExpExpLst;
algorithm
  outExpExpLst := match inVar
    local
      list<DAE.Exp> tyexps,bndexp,exps;
      DAE.Type ty;
      DAE.Binding bnd;

    case DAE.TYPES_VAR(ty = ty,binding = bnd)
      algorithm
        tyexps := getAllExps(ty);
        bndexp := getAllExpsBinding(bnd);
        exps := listAppend(tyexps, bndexp);
      then
        exps;
  end match;
end getAllExpsVar;

protected function getAllExpsBinding "Helper function to get_all_exps_var."
  input DAE.Binding inBinding;
  output list<DAE.Exp> outExpExpLst;
algorithm
  outExpExpLst := match inBinding
    local
      DAE.Exp exp;
    case DAE.EQBOUND(exp = exp) then {exp};
    case DAE.UNBOUND() then {};
    case DAE.VALBOUND() then {};
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("-- Types.getAllExpsBinding failed\n");
      then
        fail();
  end match;
end getAllExpsBinding;

public function isBoxedType
  input DAE.Type ty;
  output Boolean b;
algorithm
  b := match ty
    case DAE.T_STRING() then true;
    case DAE.T_METAPOLYMORPHIC() then true;
    case DAE.T_FUNCTION() then true;
    case DAE.T_METABOXED() then true;
    case DAE.T_ANYTYPE() then true;
    case DAE.T_UNKNOWN() then true;
    case DAE.T_NORETCALL() then true;
    case DAE.T_CODE() then true;
    case DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) then true;
    else false;
  end match;
end isBoxedType;

public function boxIfUnboxedType
  input DAE.Type ty;
  output DAE.Type outType;
algorithm
  outType := match ty
    case DAE.T_TUPLE() then DAE.T_TUPLE(list(boxIfUnboxedType(t) for t in ty.types), ty.names);
    else if isBoxedType(ty) then ty else DAE.T_METABOXED(ty);
  end match;
end boxIfUnboxedType;

public function unboxedType
  input DAE.Type ity;
  output DAE.Type out;
algorithm
  out := match ity
    local
      list<DAE.Type> tys;
      Type t, ty;

    case DAE.T_METABOXED() then unboxedType(ity.ty);

    case t as DAE.T_ARRAY()
      algorithm
        t.ty := unboxedType(t.ty);
      then t;

    else ity;
  end match;
end unboxedType;

public function superType "find the supertype of the two types"
  input DAE.Type inType1;
  input DAE.Type inType2;
  output DAE.Type out;
algorithm
  out :=
  matchcontinue (inType1,inType2)
    local
      Type t1,t2,tp;
      list<DAE.Type> type_list1,type_list2;
      Absyn.Path path1,path2;

    case (DAE.T_ANYTYPE(),t2) then t2;
    case (t1,DAE.T_ANYTYPE()) then t1;
    case (DAE.T_UNKNOWN(),t2) then t2;
    case (t1,DAE.T_UNKNOWN()) then t1;
    case (_,t2 as DAE.T_METAPOLYMORPHIC()) then t2;

    case (DAE.T_TUPLE(types = type_list1),DAE.T_TUPLE(types = type_list2))
      then DAE.T_TUPLE(List.threadMap(type_list1,type_list2,superType), NONE());

    case (DAE.T_INTEGER(),DAE.T_REAL())
      then DAE.T_REAL_DEFAULT;

    case (DAE.T_REAL(),DAE.T_INTEGER())
      then DAE.T_REAL_DEFAULT;

    case (t1,t2)
      algorithm
        true := subtype(t1,t2);
      then t2;

    case (t1,t2)
      algorithm
        true := subtype(t2,t1);
      then t1;

  end matchcontinue;
end superType;

public function matchType
  "This function matches an expression with an expected type, and converts the
    expression to the expected type if necessary."
  input DAE.Exp inExp;
  input DAE.Type inActualType;
  input DAE.Type inExpectedType;
  input Boolean inPrintFailtrace=false;
  output DAE.Exp outExp;
  output DAE.Type outType;
algorithm
  if subtype(inExpectedType, inActualType) then
    /* TODO: Don't return ANY as type here; use the most restrictive... Else we get issues... */
    outExp := inExp;
    outType := inActualType;
  else
    try
      false := subtype(inActualType, inExpectedType);
      (outExp, outType) := typeConvert(inExp, inActualType, inExpectedType, inPrintFailtrace);
      outExp := ExpressionSimplify.simplify1(outExp);
    else
      printFailure(Flags.TYPES, "matchType", inExp, inActualType, inExpectedType);
      fail();
    end try;
  end if;
end matchType;

public function matchTypes
  "matchType, list of actual types, one expected type."
  input list<DAE.Exp> iexps;
  input list<DAE.Type> itys;
  input DAE.Type expected;
  input Boolean printFailtrace;
  output list<DAE.Exp> outExps;
  output list<DAE.Type> outTys;
algorithm
  (outExps, outTys) := matchTypes_tail(iexps, itys, expected, printFailtrace, {}, {});
end matchTypes;

protected function matchTypes_tail
  input list<DAE.Exp> iexps;
  input list<DAE.Type> itys;
  input DAE.Type expected;
  input Boolean printFailtrace;
  input list<DAE.Exp> inAccumExps;
  input list<DAE.Type> inAccumTypes;
  output list<DAE.Exp> outExps;
  output list<DAE.Type> outTys;
algorithm
  (outExps, outTys) :=
  match(iexps, itys)
    local
      DAE.Exp e;
      list<DAE.Exp> exps;
      DAE.Type ty;
      list<DAE.Type> tys;

    case (e :: exps, ty :: tys)
      algorithm
        (e, ty) := matchTypes2(e, ty, expected, printFailtrace);
        (exps, tys) := matchTypes_tail(exps, tys, expected, printFailtrace,
          e :: inAccumExps, ty :: inAccumTypes);
      then
        (exps, tys);

    case ({}, {})
      then (listReverse(inAccumExps), listReverse(inAccumTypes));

  end match;
end matchTypes_tail;

protected function matchTypes2
  input DAE.Exp inExp;
  input DAE.Type inType;
  input DAE.Type inExpected;
  input Boolean inPrintFailtrace;
  output DAE.Exp outExp;
  output DAE.Type outType;
algorithm
  (outExp, outType) := matchcontinue inPrintFailtrace
    local
      DAE.Exp e;
      DAE.Type ty, expected_ty;
      String str;

    case _
      algorithm
        ty := inType;
        expected_ty := inExpected;
        (e, ty) := matchType(inExp, ty, expected_ty, inPrintFailtrace);
      then
        (e, ty);

    else
      algorithm
        str := "- Types.matchTypes failed for " + ExpressionBasics.printExpStr(inExp)
           + " from " + TypesDump.unparseType(inType) + " to " + TypesDump.unparseType(inExpected) + "\n";
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then
        fail();

  end matchcontinue;
end matchTypes2;

protected function printFailure
"@author adrpo
 print the message only when flag is on.
 this is to speed up the flattening as we don't
 generate the strings at all."
  input Flags.DebugFlag flag;
  input String source;
  input DAE.Exp e;
  input DAE.Type e_type;
  input DAE.Type expected_type;
algorithm
  if Flags.isSet(flag) then
    Debug.traceln("- Types." + source + " failed on:" + ExpressionBasics.printExpStr(e));
    Debug.traceln("  type:" + TypesDump.unparseType(e_type) + " differs from expected\n  type:" + TypesDump.unparseType(expected_type));
  end if;
end printFailure;

public function getAllInnerTypesOfType
"Traverses all the types the input DAE.Type contains, checks if
they are of the type the given function specifies, then returns
a list of all those types."
  input DAE.Type inType;
  input TypeFn inFn;
  output list<DAE.Type> outTypes;
  partial function TypeFn
    input DAE.Type fnInType;
    output Boolean outMatch;
  end TypeFn;
algorithm
  outTypes := getAllInnerTypes({inType},{},inFn);
end getAllInnerTypesOfType;

protected function getAllInnerTypes
  "Traverses all the types that the input DAE.Type contains, and returns all
   types for which the given function returns true."
  input list<DAE.Type> inTypes;
  input list<DAE.Type> inAccum = {};
  input MatchFunc inFunc;
  output list<DAE.Type> outTypes = inAccum;

  partial function MatchFunc
    input DAE.Type inType;
    output Boolean outMatch;
  end MatchFunc;
protected
  DAE.Type ty;
  list<DAE.Type> tys;
algorithm
  for t in inTypes loop
    // Add the type to the result list if the match function return true.
    if inFunc(t) then
      outTypes := t :: outTypes;
    end if;

    // Get the inner types of the type.
    tys := match t
      local
        list<DAE.Var> fields;
        list<DAE.FuncArg> funcArgs;
      case DAE.T_ARRAY(ty = ty) then {ty};
      case DAE.T_METABOXED(ty = ty) then {ty};
      case DAE.T_TUPLE(types = tys) then tys;
      case DAE.T_COMPLEX(varLst = fields)
        then List.map(fields, getVarType);
      case DAE.T_SUBTYPE_BASIC(varLst = fields)
        then List.map(fields, getVarType);
      case DAE.T_FUNCTION(funcArg = funcArgs, funcResultType = ty)
        then ty :: List.map(funcArgs, funcArgType);
      else {};
    end match;

    // Call this function recursively to filter out the matching inner types and
    // add them to the result.
    outTypes := getAllInnerTypes(tys, outTypes, inFunc);
  end for;
end getAllInnerTypes;

public function makeExpDimensionsUnknown
  input DAE.Type ty;
  input Integer dummy;
  output DAE.Type oty = ty;
  output Integer odummy = dummy;
algorithm
  oty := match oty
    case DAE.T_ARRAY(dims={DAE.DIM_EXP()})
      algorithm
        oty.dims := {DAE.DIM_UNKNOWN()};
      then oty;
    else oty;
  end match;
end makeExpDimensionsUnknown;

public function traverseType
  input DAE.Type ty;
  input A arg;
  input Func fn;
  output DAE.Type oty;
  output A a = arg;
  replaceable type A subtypeof Any;
  partial function Func
    input DAE.Type ty;
    input A arg;
    output DAE.Type oty;
    output A oarg;
  end Func;
algorithm
  (oty,a) := match ty
    local
      list<DAE.Type> tys;
      Type tyInner;
      String str;
      list<DAE.Var> vars;
      list<DAE.FuncArg> farg;

    case DAE.T_INTEGER() then (ty,a);
    case DAE.T_REAL() then (ty,a);
    case DAE.T_STRING() then (ty,a);
    case DAE.T_BOOL() then (ty,a);
    case DAE.T_CLOCK() then (ty,a);
    case DAE.T_ENUMERATION() then (ty,a);
    case DAE.T_NORETCALL() then (ty,a);
    case DAE.T_UNKNOWN() then (ty,a);
    case DAE.T_METAPOLYMORPHIC() then (ty,a);
    case DAE.T_CODE() then (ty,a);

    case oty as DAE.T_METABOXED()
      algorithm
        (tyInner,a) := traverseType(oty.ty, a, fn);
        oty.ty := tyInner;
      then (oty,a);
    case oty as DAE.T_ARRAY()
      algorithm
        (tyInner,a) := traverseType(oty.ty, a, fn);
        oty.ty := tyInner;
      then (oty,a);
    case oty as DAE.T_FUNCTION_REFERENCE_VAR()
      algorithm
        (tyInner,a) := traverseType(oty.functionType, a, fn);
        oty.functionType := tyInner;
      then (oty,a);
    case oty as DAE.T_FUNCTION_REFERENCE_FUNC()
      algorithm
        (tyInner,a) := traverseType(oty.functionType, a, fn);
        oty.functionType := tyInner;
      then (oty,a);

    case oty as DAE.T_TUPLE()
      algorithm
        (tys,a) := traverseTupleType(oty.types, a, fn);
        oty.types := tys;
      then (oty, a);

    case oty as DAE.T_COMPLEX()
      algorithm
        (vars, a) := traverseVarTypes(oty.varLst, a, fn);
        oty.varLst := vars;
      then (oty, a);

    case oty as DAE.T_SUBTYPE_BASIC()
      algorithm
        (vars, a) := traverseVarTypes(oty.varLst, a, fn);
        (tyInner,a) := traverseType(oty.complexType, a, fn);
        oty.varLst := vars;
        oty.complexType := tyInner;
      then (oty, a);

    case oty as DAE.T_FUNCTION()
      algorithm
        (farg, a) := traverseFuncArg(oty.funcArg, a, fn);
        (tyInner, a) := traverseType(oty.funcResultType, a, fn);
        oty.funcArg := farg;
        oty.funcResultType := tyInner;
      then (oty, a);

    else
      algorithm
        str := "Types.traverseType not implemented correctly: " + TypesDump.unparseType(ty);
        Error.addMessage(Error.INTERNAL_ERROR,{str});
      then
        fail();
  end match;
  (oty, a) := fn(oty, a);
end traverseType;

protected function traverseTupleType
  input list<DAE.Type> itys;
  input A ia;
  input Func fn;
  output list<DAE.Type> otys;
  output A oa;
  replaceable type A subtypeof Any;
  partial function Func
    input DAE.Type ty;
    input A arg;
    output DAE.Type oty;
    output A oarg;
  end Func;
algorithm
  (otys,oa) := match (itys, ia)
    local
      Type ty;
      list<DAE.Type> tys;
      A a;

    case ({}, a) then ({},a);
    case (ty::tys, a)
      algorithm
        (ty,a) := traverseType(ty, a, fn);
        (tys,a) := traverseTupleType(tys, a, fn);
      then (ty::tys,a);
  end match;
end traverseTupleType;

protected function traverseVarTypes
  input list<DAE.Var> ivars;
  input A ia;
  input Func fn;
  output list<DAE.Var> ovars;
  output A oa;
  replaceable type A subtypeof Any;
  partial function Func
    input DAE.Type ty;
    input A arg;
    output DAE.Type oty;
    output A oarg;
  end Func;
algorithm
  (ovars,oa) := match (ivars, ia)
    local
      DAE.Var var;
      DAE.Type ty;
      list<DAE.Var> vars;
      A a;

    case ({}, a) then ({},a);
    case (var::vars, a)
      algorithm
        ty := getVarType(var);
        (ty, a) := traverseType(ty, a, fn);
        var := setVarType(var,ty);
        (vars,a) := traverseVarTypes(vars,a,fn);
      then (var::vars,a);
  end match;
end traverseVarTypes;

protected function traverseFuncArg
  input list<DAE.FuncArg> iargs;
  input A ia;
  input Func fn;
  output list<DAE.FuncArg> oargs;
  output A oa;
  replaceable type A subtypeof Any;
  partial function Func
    input DAE.Type ty;
    input A arg;
    output DAE.Type oty;
    output A oarg;
  end Func;
algorithm
  (oargs,oa) := match (iargs,ia)
    local
      list<DAE.FuncArg> args;
      A a;
      DAE.FuncArg arg;
      DAE.Type ty;

    case ({},a) then ({},a);
    case ((arg as DAE.FUNCARG())::args,a)
      algorithm
        (ty, a) := traverseType(arg.ty, a, fn);
        arg.ty := ty;
        (args,a) := traverseFuncArg(args,a,fn);
      then (arg::args, a);
  end match;
end traverseFuncArg;

protected function optInteger
  input Option<Integer> inInt;
  output Integer outInt;
algorithm
  outInt := match inInt
    local Integer i;
    case SOME(i) then i;
    else -1;
  end match;
end optInteger;

public function typeToValue "This function builds Values.Value out of a type using generated bindings."
  input DAE.Type inType;
  output Values.Value defaultValue;
algorithm
  defaultValue := matchcontinue inType
    local
      list<DAE.Var> vars;
      list<String> comp;
      ClassInf.State st;
      Type t;
      list<DAE.Type> tys;
      String s1;
      Absyn.Path path;
      Integer i;
      Option<Integer> iOpt;
      Values.Value v;
      list<Values.Value> valueLst, ordered;

    case DAE.T_INTEGER() then Values.INTEGER(0);
    case DAE.T_REAL() then Values.REAL(0.0);
    case DAE.T_STRING() then Values.STRING("<EMPTY>");
    case DAE.T_BOOL() then Values.BOOL(false);
    case DAE.T_ENUMERATION(index = iOpt, path = path)
      algorithm
        i := optInteger(iOpt);
      then
        Values.ENUM_LITERAL(path, i);

    case DAE.T_COMPLEX(complexClassType = st,varLst = vars)
      algorithm
        (ordered, comp) := varsToValues(vars);
        path := ClassInfUtil.getStateName(st);
      then
        Values.RECORD(path, ordered, comp, -1);

    case DAE.T_SUBTYPE_BASIC(complexType = t)
      algorithm
        v := typeToValue(t);
      then
        v;

    case DAE.T_ARRAY(dims = {DAE.DIM_INTEGER(i)},ty = t)
      algorithm
        v := typeToValue(t);
        valueLst := List.fill(v, i);
      then
        Values.ARRAY(valueLst, {i});

    case DAE.T_TUPLE(types = tys)
      algorithm
        valueLst := List.map(tys, typeToValue);
        v := Values.TUPLE(valueLst);
      then
        v;

    case DAE.T_UNKNOWN() then Values.META_FAIL();


    // All the other ones we don't handle
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Types.typeToValue failed on unhandled Type ");
        s1 := TypesDump.printTypeStr(inType);
        Debug.traceln(s1);
      then
        fail();

  end matchcontinue;
end typeToValue;

public function varsToValues "Translates a list of Var list to Values.Value, the
  names of the variables as component names.
  Used e.g. when retrieving the type of a record value."
  input list<DAE.Var> inVarLst;
  output list<Values.Value> outValuesValueLst;
  output list<String> outExpIdentLst;
algorithm
  (outValuesValueLst,outExpIdentLst) := matchcontinue inVarLst
    local
      DAE.Type tp;
      list<DAE.Var> rest;
      Values.Value v;
      list<Values.Value> restVals;
      String id;
      list<String> restIds;

    case {} then ({}, {});

    case DAE.TYPES_VAR(name = id,ty = tp)::rest
      algorithm
        v := typeToValue(tp);
        (restVals, restIds) := varsToValues(rest);
      then
        (v::restVals, id::restIds);

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Types.varsToValues failed\n");
      then
        fail();
  end matchcontinue;
end varsToValues;

protected function makeDummyExpFromType
  "Creates a dummy expression from a type. Used by typeConvertArray to handle
  empty arrays."
  input DAE.Type inType;
  output DAE.Exp outExp;
algorithm
  outExp := match inType
    local
      Type ty;
      DAE.Dimension dim;
      Integer idim;
      DAE.Exp exp;
      list<DAE.Exp> expl;
      DAE.Type ety;

    case DAE.T_INTEGER() then DAE.ICONST(0);
    case DAE.T_REAL() then DAE.RCONST(0.0);
    case DAE.T_STRING() then DAE.SCONST("");
    case DAE.T_BOOL() then DAE.BCONST(false);
    case DAE.T_ENUMERATION() then getNthEnumLiteral(inType, 1);
    case DAE.T_ARRAY(ty = ty, dims = {dim})
      algorithm
        idim := Expression.dimensionSize(dim);
        exp := makeDummyExpFromType(ty);
        ety := Expression.typeof(exp);
        ety := Expression.liftArrayLeft(ety, dim);
        expl := List.fill(exp, idim);
      then
        DAE.ARRAY(ety, true, expl);

  end match;
end makeDummyExpFromType;

public function isUnknownType
  "Return true if the type is DAE.T_UNKNOWN or DAE.T_ANYTYPE"
  input DAE.Type inType;
  output Boolean b;
algorithm
  b := match inType
    case DAE.T_UNKNOWN() then true;
    case DAE.T_ANYTYPE() then true;
    else false;
  end match;
end isUnknownType;

protected function classTypeEqualIfRecord
  input ClassInf.State st1;
  input ClassInf.State st2;
  output Boolean b;
algorithm
  b := match (st1,st2)
    local
      Absyn.Path p1,p2;
    case (ClassInf.RECORD(p1),ClassInf.RECORD(p2)) then AbsynUtil.pathEqual(p1,p2);
    else true;
  end match;
end classTypeEqualIfRecord;

public function hasBinding
  input DAE.Var inVar;
  output Boolean b;
algorithm
  b := match inVar
    case DAE.TYPES_VAR(binding = DAE.UNBOUND()) then false;
    else true;
  end match;
end hasBinding;

public function typeErrorSanityCheck
  input String inType1;
  input String inType2;
  input SourceInfo inInfo;
algorithm
  if stringEq(inType1, inType2) then
    Error.addSourceMessage(Error.ERRONEOUS_TYPE_ERROR, {inType1}, inInfo);
    fail();
  end if;
end typeErrorSanityCheck;

public function dimNotFixed
  input DAE.Dimension dim;
  output Boolean b;
algorithm
  b := match dim
    case DAE.DIM_UNKNOWN() then true;
    case DAE.DIM_EXP() then true;
    else false;
  end match;
end dimNotFixed;

function isArrayWithUnknownDimension
  input DAE.Type ty;
  output Boolean b;
algorithm
  b := match ty
    case DAE.T_ARRAY() then max(
        match d case DAE.DIM_UNKNOWN() then true; else false; end match
      for d in TypesDump.getDimensions(ty));
    else false;
  end match;
end isArrayWithUnknownDimension;

protected function isBuiltin
  input DAE.FunctionBuiltin a;
  output Boolean b;
algorithm
  b := match a
    case DAE.FUNCTION_NOT_BUILTIN() then false;
    else true;
  end match;
end isBuiltin;

public function builtinName
  input DAE.FunctionBuiltin isbuiltin;
  output Option<String> name;
algorithm
  name := match isbuiltin case DAE.FUNCTION_BUILTIN() then isbuiltin.name; else NONE(); end match;
end builtinName;

public function funcArgType
  input DAE.FuncArg arg;
  output DAE.Type ty;
algorithm
  DAE.FUNCARG(ty=ty) := arg;
end funcArgType;

public function setFuncArgName
  input DAE.FuncArg arg;
  input String name;
  output DAE.FuncArg outArg;
protected
  DAE.Type ty;
  DAE.Const const;
  DAE.VarParallelism par;
  Option<DAE.Exp> defaultBinding;
algorithm
  DAE.FUNCARG(_,ty,const,par,defaultBinding) := arg;
  outArg := DAE.FUNCARG(name,ty,const,par,defaultBinding);
end setFuncArgName;

public function isFunctionReferenceVar
  input DAE.Type ty;
  output Boolean b;
algorithm
  b := match ty
    case DAE.T_FUNCTION_REFERENCE_VAR() then true;
    else false;
  end match;
end isFunctionReferenceVar;

public function isFunctionPointer
  input DAE.Type inType;
  output Boolean outIsFunPtr;
algorithm
  outIsFunPtr := match inType
    case DAE.T_FUNCTION(functionAttributes =
      DAE.FUNCTION_ATTRIBUTES(isFunctionPointer = true)) then true;
    else false;
  end match;
end isFunctionPointer;

public function getAttributes
  input DAE.Type inType;
  output list<DAE.Var> outAttributes;
algorithm
  outAttributes := match inType
    case DAE.T_REAL() then inType.varLst;
    case DAE.T_INTEGER() then inType.varLst;
    case DAE.T_STRING() then inType.varLst;
    case DAE.T_BOOL() then inType.varLst;
    case DAE.T_ENUMERATION() then inType.attributeLst;
    case DAE.T_SUBTYPE_BASIC() then getAttributes(inType.complexType);
    else {};
  end match;
end getAttributes;

protected function unboxedTypeTraverseHelper<T>
  input DAE.Type ty;
  input T dummy;
  output DAE.Type oty = unboxedType(ty);
  output T odummy = dummy;
end unboxedTypeTraverseHelper;

public function isExpandableConnector
"@author: adrpo
  this function checks if the given type is an expandable connector"
  input DAE.Type ty;
  output Boolean isExpandable;
algorithm
  isExpandable := match ty
    case DAE.T_COMPLEX(complexClassType = ClassInf.CONNECTOR(_,true)) then true;
    // TODO! check if subtype is needed here
    case DAE.T_SUBTYPE_BASIC(complexClassType = ClassInf.CONNECTOR(_,true)) then true;
    else false;
  end match;
end isExpandableConnector;

public function getBasicType
  input DAE.Type ty;
  output DAE.Type outType;
algorithm
  outType := match ty
    case DAE.Type.T_ARRAY() then getBasicType(ty.ty);
    case DAE.Type.T_SUBTYPE_BASIC() then getBasicType(ty.complexType);
    else ty;
  end match;
end getBasicType;

annotation(__OpenModelica_Interface="frontend_base");
end Types;

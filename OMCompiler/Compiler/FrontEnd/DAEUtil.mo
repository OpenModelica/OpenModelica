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

encapsulated package DAEUtil
" file:        DAEUtil.mo
  package:     DAE
  description: DAE management and output


  This module exports some helper functions to the DAE AST."

import Absyn;
import AbsynUtil;
import ClassInf;
import DAE;
import DAEDumpTypes;
import SCode;
import Values;
import ValuesUtil;
import HashTable;

protected
import Algorithm;
import BaseHashTable;
import AvlTreePathFunction;
import ComponentReference;
import ComponentReferenceBasics;
import DAEDump;
import Debug;
import ElementSource;
import Error;
import Expression;
protected import ExpressionBasics;
import ExpressionSimplify;
import Flags;
import List;
import Types;
import Util;
import VarTransform;
import MetaModelica.Dangerous.listReverseInPlace;

public function const2VarKind
  input DAE.Const const;
  output DAE.VarKind kind;
algorithm
  kind := match const
    case DAE.C_VAR() then DAE.VARIABLE();
    case DAE.C_PARAM() then DAE.PARAM();
    case DAE.C_CONST() then DAE.CONST();
  end match;
end const2VarKind;

public function expTypeElementType "returns the element type of an array"
  input DAE.Type tp;
  output DAE.Type eltTp;
algorithm
  eltTp := match tp
    local
      DAE.Type ty;
    case DAE.T_ARRAY(ty=ty) then expTypeElementType(ty);
    else tp;
  end match;
end expTypeElementType;

public function expTypeComplex "returns true if type is complex type"
  input DAE.Type tp;
  output Boolean isComplex;
algorithm
  isComplex := match tp
    case DAE.T_COMPLEX() then true;
    else false;
  end match;
end expTypeComplex;

public function expTypeArray "returns true if type is array type
Alternative names: isArrayType, isExpTypeArray"
  input DAE.Type tp;
  output Boolean isArray;
algorithm
  isArray := match tp
    case DAE.T_ARRAY() then true;
    else false;
  end match;
end expTypeArray;

public function expTypeTuple
"returns true if type is tuple type."
  input DAE.Type tp;
  output Boolean isTuple;
algorithm
  isTuple := match tp
    case DAE.T_TUPLE() then true;
    else false;
  end match;
end expTypeTuple;

public function expTypeArrayDimensions "returns the array dimensions of an ExpType"
  input DAE.Type tp;
  output list<Integer> dims;
algorithm
  dims := match tp
    local DAE.Dimensions array_dims;
    case DAE.T_ARRAY(dims=array_dims) algorithm
      dims := List.map(array_dims, Expression.dimensionSize);
    then dims;
  end match;
end expTypeArrayDimensions;

public function typeExp
 "Converts a type to an expression, covering constants and parameters."
  input DAE.Type tp;
  output DAE.Exp exp;
algorithm
  exp := match tp
    local
      DAE.Dimension dim;
      list<DAE.Dimension> rest;
    case DAE.T_ARRAY(dims = dim :: rest) algorithm
      exp := dimExp(dim);
      for d in rest loop
        exp := DAE.BINARY(exp, DAE.MUL(DAE.T_INTEGER_DEFAULT), dimExp(d));
      end for;
    then exp;
    else DAE.ICONST(1);
  end match;
end typeExp;

public function dimExp
 "Converts a dimension to an expression, covering constants and parameters."
  input DAE.Dimension dim;
  output DAE.Exp exp;
algorithm
  exp := match dim
    local
      Integer iconst;
    case DAE.DIM_INTEGER(iconst) then
      DAE.ICONST(iconst);
    case DAE.DIM_EXP(exp) then
      exp;
    else algorithm
      Error.addMessage(Error.DIMENSION_NOT_KNOWN, {anyString(dim)});
    then fail();
  end match;
end dimExp;

public function derivativeOrder "
Function to sort derivatives.
Used for Util.sort"
  input tuple<Integer,DAE.derivativeCond> e1,e2; //greaterThanFunc
  output Boolean b;
protected
  Integer i1,i2;
algorithm
  b := match(e1,e2)
    case((i1,_),(i2,_))
      then Util.isIntGreater(i1,i2);
  end match;
end derivativeOrder;

public function getEmptyVarAttr
  input DAE.Type ty;
  output Option<DAE.VariableAttributes> attr;
algorithm
  attr := match Types.getBasicType(ty)
    case DAE.Type.T_REAL()        then SOME(DAE.emptyVarAttrReal);
    case DAE.Type.T_INTEGER()     then SOME(DAE.emptyVarAttrInt);
    case DAE.Type.T_BOOL()        then SOME(DAE.emptyVarAttrBool);
    case DAE.Type.T_STRING()      then SOME(DAE.emptyVarAttrString);
    case DAE.Type.T_ENUMERATION() then SOME(DAE.emptyVarAttrEnum);
    case DAE.Type.T_CLOCK()       then SOME(DAE.emptyVarAttrClock);
    else NONE();
  end match;
end getEmptyVarAttr;

public function varCref " returns the component reference of a variable"
  input DAE.Element elt;
  output DAE.ComponentRef cr;
algorithm
  DAE.VAR(componentRef = cr) := elt;
end varCref;

public function getVariableAttributes " gets the attributes of a DAE.Element that is VAR"
  input DAE.Element elt;
  output Option<DAE.VariableAttributes> variableAttributesOption;
algorithm
  DAE.VAR(variableAttributesOption=variableAttributesOption) := elt;
end getVariableAttributes;

public function getMinMax "
Author: BZ, returns a list of optional exp, {opt<Min> opt<Max} "
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output list<Option<DAE.Exp>> oExps;
algorithm
  oExps := match inVariableAttributesOption
  local
    Option<DAE.Exp> e1,e2;

    case SOME(DAE.VAR_ATTR_ENUMERATION(min = e1, max = e2)) then {e1, e2};
    case SOME(DAE.VAR_ATTR_INT(min = e1, max = e2)) then {e1, e2};
    case SOME(DAE.VAR_ATTR_REAL(min = e1, max = e2)) then {e1, e2};
  else {};

  end match;
end getMinMax;

public function getMinMaxValues
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output Option<DAE.Exp> outMinValue;
  output Option<DAE.Exp> outMaxValue;
algorithm
  (outMinValue, outMaxValue) := match inVariableAttributesOption
  local
    Option<DAE.Exp> minValue, maxValue;

    case SOME(DAE.VAR_ATTR_ENUMERATION(min = minValue, max = maxValue))
  then (minValue, maxValue);

    case SOME(DAE.VAR_ATTR_INT(min = minValue, max = maxValue))
  then (minValue, maxValue);

    case SOME(DAE.VAR_ATTR_REAL(min = minValue, max = maxValue))
  then (minValue, maxValue);

  else (NONE(), NONE());
  end match;
end getMinMaxValues;

public function setMinMax
  "Sets the min and max attributes. If inAttr is NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> inAttr;
  input Option<DAE.Exp> inMin;
  input Option<DAE.Exp> inMax;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := match inAttr
    local
      Option<DAE.Exp> q,u,du,f,n,i;
      Option<DAE.StateSelect> ss;
      Option<DAE.Uncertainty> unc;
      Option<DAE.Distribution> distOpt;
      Option<DAE.Exp> eb;
      Option<Boolean> ip,fn;
      Option<DAE.StartOrigin> so;
      Option<DAE.Exp> min,max;

    case SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,ip,fn,so))
      then if referenceEq(min,inMin) and referenceEq(max,inMax) then inAttr else SOME(DAE.VAR_ATTR_REAL(q,u,du,inMin,inMax,i,f,n,ss,unc,distOpt,eb,ip,fn,so));

    case SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,ip,fn,so))
      then if referenceEq(min,inMin) and referenceEq(max,inMax) then inAttr else SOME(DAE.VAR_ATTR_INT(q,inMin,inMax,i,f,unc,distOpt,eb,ip,fn,so));

    case SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,ip,fn,so))
      then if referenceEq(min,inMin) and referenceEq(max,inMax) then inAttr else SOME(DAE.VAR_ATTR_ENUMERATION(q,inMin,inMax,u,du,eb,ip,fn,so));

    case NONE()
      then SOME(DAE.VAR_ATTR_REAL(NONE(),NONE(),NONE(),inMin,inMax,NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE()));
  end match;
end setMinMax;

public function getStartAttr "
  Return the start attribute."
  input Option<DAE.VariableAttributes> inAttributes;
  input DAE.Type inType;
  output DAE.Exp start;
protected
  DAE.Exp e;
algorithm
  start := match inAttributes
    case SOME(DAE.VAR_ATTR_REAL(start = SOME(e))) then e;
    case SOME(DAE.VAR_ATTR_INT(start = SOME(e))) then e;
    case SOME(DAE.VAR_ATTR_BOOL(start = SOME(e))) then e;
    case SOME(DAE.VAR_ATTR_STRING(start = SOME(e))) then e;
    case SOME(DAE.VAR_ATTR_ENUMERATION(start = SOME(e))) then e;
    else
      match Types.getBasicType(inType)
        case DAE.Type.T_INTEGER() then DAE.ICONST(0);
        case DAE.Type.T_STRING() then DAE.SCONST("");
        case DAE.Type.T_BOOL() then DAE.BCONST(false);
        case DAE.Type.T_ENUMERATION() then Types.getNthEnumLiteral(inType, 1);
        else DAE.RCONST(0.0);
      end match;
  end match;
end getStartAttr;

public function getStartOrigin  "
  Return the startOrigin attribute"
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output Option<DAE.StartOrigin> startOrigin;
algorithm startOrigin:= match inVariableAttributesOption
    local
      Option<DAE.StartOrigin> so;
    case SOME(DAE.VAR_ATTR_REAL(startOrigin = so)) then so;
    case SOME(DAE.VAR_ATTR_INT(startOrigin = so)) then so;
    case SOME(DAE.VAR_ATTR_BOOL(startOrigin = so)) then so;
    case SOME(DAE.VAR_ATTR_STRING(startOrigin = so)) then so;
    case SOME(DAE.VAR_ATTR_ENUMERATION(startOrigin = so)) then so;
    case NONE() then NONE();
  end match;
end getStartOrigin;

public function getStartAttrFail "
  Return the start attribute. or fails"
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output DAE.Exp start;
algorithm start:= match inVariableAttributesOption
    local
      DAE.Exp r;
    case SOME(DAE.VAR_ATTR_REAL(start = SOME(r))) then r;
    case SOME(DAE.VAR_ATTR_INT(start = SOME(r))) then r;
    case SOME(DAE.VAR_ATTR_BOOL(start = SOME(r))) then r;
    case SOME(DAE.VAR_ATTR_STRING(start = SOME(r))) then r;
    case SOME(DAE.VAR_ATTR_ENUMERATION(start = SOME(r))) then r;
  end match;
end getStartAttrFail;

public function getNominalAttrFail "
  Return the nominal attribute. or fails"
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output DAE.Exp nominal;
algorithm nominal := match inVariableAttributesOption
    local
      DAE.Exp r;
    case SOME(DAE.VAR_ATTR_REAL(nominal = SOME(r))) then r;
  end match;
end getNominalAttrFail;

public function getMinAttrFail "
  Return the min attribute. or fails"
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output DAE.Exp outMin;
algorithm
  SOME(DAE.VAR_ATTR_REAL(min = SOME(outMin))) := inVariableAttributesOption;
end getMinAttrFail;

public function getMaxAttrFail "
  Return the max attribute. or fails"
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output DAE.Exp outMax;
algorithm
  SOME(DAE.VAR_ATTR_REAL(max = SOME(outMax))) := inVariableAttributesOption;
end getMaxAttrFail;

public function setVariableAttributes "sets the attributes of a DAE.Element that is VAR"
  input DAE.Element var;
  input Option<DAE.VariableAttributes> varOpt;
  output DAE.Element v = var;
algorithm
  v := match v
    case DAE.VAR()
      algorithm
        v.variableAttributesOption := varOpt;
      then v;
  end match;
end setVariableAttributes;

public function setStateSelect "
  sets the stateselect attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input DAE.StateSelect s;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := match attr
    local
      DAE.VariableAttributes va;
    case SOME(va as DAE.VAR_ATTR_REAL())
      algorithm
        va.stateSelectOption := SOME(s);
      then SOME(va);
    case NONE()
      then SOME(DAE.VAR_ATTR_REAL(NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),SOME(s),NONE(),NONE(),NONE(),NONE(),NONE(),NONE()));
  end match;
end setStateSelect;

public function setStartAttr "
  sets the start attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input DAE.Exp start;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := setStartAttrOption(attr,SOME(start));
end setStartAttr;

public function setStartAttrOption "
  sets the start attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input Option<DAE.Exp> start;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := match attr
    local
      DAE.VariableAttributes va;
      Option<DAE.VariableAttributes> at;
    case SOME(va as DAE.VAR_ATTR_REAL())
      algorithm
        if valueEq(va.start, start) then
          at := attr;
        else
          va.start := start;
          at := SOME(va);
        end if;
      then at;
    case SOME(va as DAE.VAR_ATTR_INT())
      algorithm
        if valueEq(va.start, start) then
          at := attr;
        else
          va.start := start;
          at := SOME(va);
        end if;
      then at;
    case SOME(va as DAE.VAR_ATTR_BOOL())
      algorithm
        if valueEq(va.start, start) then
          at := attr;
        else
          va.start := start;
          at := SOME(va);
        end if;
      then at;
    case SOME(va as DAE.VAR_ATTR_STRING())
      algorithm
        if valueEq(va.start, start) then
          at := attr;
        else
          va.start := start;
          at := SOME(va);
        end if;
      then at;
    case SOME(va as DAE.VAR_ATTR_ENUMERATION())
      algorithm
        if valueEq(va.start, start) then
          at := attr;
        else
          va.start := start;
          at := SOME(va);
        end if;
      then at;
    case NONE()
      then if isNone(start) then NONE() else SOME(DAE.VAR_ATTR_REAL(NONE(),NONE(),NONE(),NONE(),NONE(),start,NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE()));
  end match;
end setStartAttrOption;

public function setStartOrigin "
  sets the startOrigin attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input Option<DAE.StartOrigin> startOrigin;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := match attr
    local
      DAE.VariableAttributes va;
    case SOME(va as DAE.VAR_ATTR_REAL())
      algorithm
        va.startOrigin := startOrigin;
      then SOME(va);
    case SOME(va as DAE.VAR_ATTR_INT())
      algorithm
        va.startOrigin := startOrigin;
      then SOME(va);
    case SOME(va as DAE.VAR_ATTR_BOOL())
      algorithm
        va.startOrigin := startOrigin;
      then SOME(va);
    case SOME(va as DAE.VAR_ATTR_STRING())
      algorithm
        va.startOrigin := startOrigin;
      then SOME(va);
    case SOME(va as DAE.VAR_ATTR_ENUMERATION())
      algorithm
        va.startOrigin := startOrigin;
      then SOME(va);
    case NONE()
      then if isNone(startOrigin) then NONE() else SOME(DAE.VAR_ATTR_REAL(NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),startOrigin));
  end match;
end setStartOrigin;

public function getNominalAttr "
  returns the nominal attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  output DAE.Exp nominal;
algorithm
  nominal:= match attr
    local
      DAE.Exp n;
    case SOME(DAE.VAR_ATTR_REAL(nominal=SOME(n))) then n;
    else DAE.RCONST(1.0);
  end match;
end getNominalAttr;

public function setNominalAttr "
  sets the nominal attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input DAE.Exp nominal;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := match attr
    local
      DAE.VariableAttributes va;
    case SOME(va as DAE.VAR_ATTR_REAL())
      algorithm
        va.nominal := SOME(nominal);
      then SOME(va);
    case NONE()
      then SOME(DAE.VAR_ATTR_REAL(NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),SOME(nominal),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE()));
  end match;
end setNominalAttr;

public function setElementVarVisibility "
  This function takes a VAR elemets and sets var visibility."
  input DAE.Element elt;
  input DAE.VarVisibility visibility;
  output DAE.Element e = elt;
algorithm
  e := match e
    case DAE.VAR()
      algorithm
        e.protection := visibility;
      then e;
    else e;
  end match;
end setElementVarVisibility;

public function setElementVarDirection "
  This function takes a VAR elemets and sets var direction."
  input DAE.Element elt;
  input DAE.VarDirection direction;
  output DAE.Element e = elt;
algorithm
  e := match e
    case DAE.VAR()
      algorithm
        e.direction := direction;
      then e;
    else e;
  end match;
end setElementVarDirection;

public function setElementVarBinding
  "Sets the binding of a VAR DAE.Element."
  input DAE.Element elt;
  input Option<DAE.Exp> binding;
  output DAE.Element e = elt;
algorithm
  e := match e
    case DAE.VAR()
      algorithm
        e.binding := binding;
      then e;
    else e;
  end match;
end setElementVarBinding;

public function setProtectedAttr "
  sets the start attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input Boolean isProtected;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr:=
  match attr
    local
      Option<DAE.Exp> q,u,du,i,f,n,min,max;
      Option<DAE.StartOrigin> so;
      Option<DAE.StateSelect> ss;
      Option<DAE.Uncertainty> unc;
      Option<DAE.Distribution> distOpt;
      Option<DAE.Exp> eb;
      Option<Boolean> fn;

    case SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,_,fn,so))
      then SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,SOME(isProtected),fn,so));
    case SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,_,fn,so))
      then SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,SOME(isProtected),fn,so));
    case SOME(DAE.VAR_ATTR_BOOL(q,i,f,eb,_,fn,so))
      then SOME(DAE.VAR_ATTR_BOOL(q,i,f,eb,SOME(isProtected),fn,so));
    case SOME(DAE.VAR_ATTR_STRING(q,i,f,eb,_,fn,so))
      then SOME(DAE.VAR_ATTR_STRING(q,i,f,eb,SOME(isProtected),fn,so));
    case SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,_,fn,so))
      then SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,SOME(isProtected),fn,so));
    case SOME(DAE.VAR_ATTR_CLOCK(fn,_))
      then SOME(DAE.VAR_ATTR_CLOCK(fn,SOME(isProtected)));
    case NONE()
      // lochel: maybe we should let this case just fail
      then setProtectedAttr(SOME(DAE.emptyVarAttrReal), isProtected);
  end match;
end setProtectedAttr;

public function getProtectedAttr "
  retrieves the protected attribute form VariableAttributes."
  input Option<DAE.VariableAttributes> attr;
  output Boolean isProtected;
algorithm
  isProtected := match attr
    case SOME(DAE.VAR_ATTR_REAL(isProtected=SOME(isProtected))) then isProtected;
    case SOME(DAE.VAR_ATTR_INT(isProtected=SOME(isProtected))) then isProtected;
    case SOME(DAE.VAR_ATTR_BOOL(isProtected=SOME(isProtected))) then isProtected;
    case SOME(DAE.VAR_ATTR_STRING(isProtected=SOME(isProtected))) then isProtected;
    case SOME(DAE.VAR_ATTR_ENUMERATION(isProtected=SOME(isProtected))) then isProtected;
    case SOME(DAE.VAR_ATTR_CLOCK(isProtected=SOME(isProtected))) then isProtected;
    else false;
  end match;
end getProtectedAttr;

public function setFixedAttr "Function: setFixedAttr
Sets the start attribute:fixed to inputarg"
  input Option<DAE.VariableAttributes> attr;
  input Option<DAE.Exp> fixed;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr:=
  match attr
    local
      Option<DAE.Exp> q,u,du,n,ini,min,max;
      Option<DAE.StartOrigin> so;
      Option<DAE.StateSelect> ss;
      Option<DAE.Uncertainty> unc;
      Option<DAE.Distribution> distOpt;
      Option<DAE.Exp> eb;
      Option<Boolean> ip,fn;

    case SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,ini,_,n,ss,unc,distOpt,eb,ip,fn,so))
      then SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,ini,fixed,n,ss,unc,distOpt,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_INT(q,min,max,ini,_,unc,distOpt,eb,ip,fn,so))
      then SOME(DAE.VAR_ATTR_INT(q,min,max,ini,fixed,unc,distOpt,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_BOOL(q,ini,_,eb,ip,fn,so))
    then SOME(DAE.VAR_ATTR_BOOL(q,ini,fixed,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_STRING(q,ini,_,eb,ip,fn,so))
    then SOME(DAE.VAR_ATTR_STRING(q,ini,fixed,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,_,eb,ip,fn,so))
      then SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,fixed,eb,ip,fn,so));
  end match;
end setFixedAttr;

public function getFixedAttr "
  retrieves the protected attribute form VariableAttributes."
  input Option<DAE.VariableAttributes> attr;
  output Option<DAE.Exp> isFixed;
algorithm
  isFixed := match attr
    case SOME(DAE.VAR_ATTR_REAL(fixed=isFixed)) then isFixed;
    case SOME(DAE.VAR_ATTR_INT(fixed=isFixed)) then isFixed;
    case SOME(DAE.VAR_ATTR_BOOL(fixed=isFixed)) then isFixed;
    case SOME(DAE.VAR_ATTR_STRING(fixed=isFixed)) then isFixed;
    case SOME(DAE.VAR_ATTR_ENUMERATION(fixed=isFixed)) then isFixed;
    else NONE();
  end match;
end getFixedAttr;

public function setFinalAttr "
  sets the start attribute. If NONE(), assumes Real attributes."
  input Option<DAE.VariableAttributes> attr;
  input Boolean finalPrefix;
  output Option<DAE.VariableAttributes> outAttr;
algorithm
  outAttr := match attr
    local
      Option<DAE.Exp> q,u,du,i,f,n,min,max;
      Option<DAE.StartOrigin> so;
      Option<DAE.StateSelect> ss;
      Option<DAE.Uncertainty> unc;
      Option<DAE.Distribution> distOpt;
      Option<DAE.Exp> eb;
      Option<Boolean> ip;

    case SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,ip,_,so))
      then SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,ip,SOME(finalPrefix),so));
    case SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,ip,_,so))
      then SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,ip,SOME(finalPrefix),so));
    case SOME(DAE.VAR_ATTR_BOOL(q,i,f,eb,ip,_,so))
    then SOME(DAE.VAR_ATTR_BOOL(q,i,f,eb,ip,SOME(finalPrefix),so));
    // BTH
    case SOME(DAE.VAR_ATTR_CLOCK(ip,_))
      then SOME(DAE.VAR_ATTR_CLOCK(ip,SOME(finalPrefix)));
    case SOME(DAE.VAR_ATTR_STRING(q,i,f,eb,ip,_,so))
    then SOME(DAE.VAR_ATTR_STRING(q,i,f,eb,ip,SOME(finalPrefix),so));
    case SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,ip,_,so))
      then SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,ip,SOME(finalPrefix),so));
    case NONE()
      then SOME(DAE.VAR_ATTR_REAL(NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),SOME(finalPrefix),NONE()));
  end match;
end setFinalAttr;

public function getFinalAttr "
  returns true if have final attr."
  input Option<DAE.VariableAttributes> attr;
  output Boolean finalPrefix;
algorithm
  finalPrefix := match attr
    local Boolean b;
    case SOME(DAE.VAR_ATTR_REAL(finalPrefix=SOME(b))) then b;
    case SOME(DAE.VAR_ATTR_INT(finalPrefix=SOME(b))) then b;
    case SOME(DAE.VAR_ATTR_BOOL(finalPrefix=SOME(b))) then b;
    case SOME(DAE.VAR_ATTR_STRING(finalPrefix=SOME(b))) then b;
    case SOME(DAE.VAR_ATTR_ENUMERATION(finalPrefix=SOME(b))) then b;
    case SOME(DAE.VAR_ATTR_CLOCK(finalPrefix=SOME(b))) then b;
  else false;
  end match;
end getFinalAttr;

public function boolVarVisibility "Function: boolVarVisibility
Takes a DAE.varprotection and returns true/false (is_protected / not)"
  input DAE.VarVisibility vp;
  output Boolean prot;
algorithm
  prot := match vp
    case DAE.PUBLIC() then false;
    case DAE.PROTECTED() then true;
    else algorithm print("- DAEUtil.boolVarVisibility failed\n"); then fail();
  end match;
end boolVarVisibility;

public function hasStartAttr "
  Returns true if variable attributes defines a start value."
  input Option<DAE.VariableAttributes> inVariableAttributesOption;
  output Boolean hasStart;
algorithm
  hasStart:= match inVariableAttributesOption
    local
    case SOME(DAE.VAR_ATTR_REAL(start = SOME(_))) then true;
    case SOME(DAE.VAR_ATTR_INT(start = SOME(_))) then true;
    case SOME(DAE.VAR_ATTR_BOOL(start = SOME(_))) then true;
    case SOME(DAE.VAR_ATTR_STRING(start = SOME(_))) then true;
    else false;
  end match;
end hasStartAttr;

public function getMatchingElements "author:  LS

  Retrive the elements for which the function given as second argument
  succeeds.
"
  input list<DAE.Element> elist;
  input FuncTypeElementTo cond;
  output list<DAE.Element> oelist;
  partial function FuncTypeElementTo
    input DAE.Element inElement;
    output Boolean outMatch;
  end FuncTypeElementTo;
algorithm
  oelist := List.filterOnTrue(elist, cond);
end getMatchingElements;

public function isParameter "author: LS
  True if element is parameter.
"
  input DAE.Element inElement;
  output Boolean outB;
algorithm
  outB :=
  match inElement
    case DAE.VAR(kind = DAE.PARAM()) then true;
    else false;
  end match;
end isParameter;

public function isParameterOrConstant "
  author: BZ 2008-06
  Succeeds if element is constant/parameter.
"
  input DAE.Element inElement;
  output Boolean b;
algorithm
  b := match inElement
    case DAE.VAR(kind = DAE.CONST()) then true;
    case DAE.VAR(kind = DAE.PARAM()) then true;
    else false;
  end match;
end isParameterOrConstant;

public function isConstVar
  "Return true if variable has variability CONST."
  input DAE.Var var;
  output Boolean isConstVar = false;
algorithm
  isConstVar := match var.attributes.variability
    case SCode.CONST() then true;
    else false;
  end match;
end isConstVar;

public function isParamOrConstVarKind
  input DAE.VarKind inVarKind;
  output Boolean outIsParamOrConst;
algorithm
  outIsParamOrConst := match inVarKind
    case DAE.PARAM() then true;
    case DAE.CONST() then true;
    else false;
  end match;
end isParamOrConstVarKind;

public function isOuterVar
  "Returns true if the element is an outer variable."
  input DAE.Element element;
  output Boolean isOuter;
algorithm
  isOuter := match element
    case DAE.VAR(innerOuter = Absyn.OUTER()) then true;
    // FIXME? adrpo: do we need this?
    // case DAE.VAR(innerOuter = Absyn.INNER_OUTER()) then true;
    else false;
  end match;
end isOuterVar;

public function getOutputElements
  input list<DAE.Element> vl;
  output list<DAE.Element> vl_1;
algorithm
  vl_1 := getMatchingElements(vl, isOutputElement);
end getOutputElements;

public function getBidirElements
  input list<DAE.Element> vl;
  output list<DAE.Element> vl_1;
algorithm
  vl_1 := getMatchingElements(vl, isBidirElement);
end getBidirElements;

public function getInputVars "
  Retrieve all input variables from an Element list.
"
  input list<DAE.Element> vl;
  output list<DAE.Element> vl_1;
algorithm
  vl_1 := getMatchingElements(vl, isInput);
end getInputVars;

public function isFlowVar
  "Succeeds if the given variable has a flow prefix."
  input DAE.Element inElement;
algorithm
  DAE.VAR(kind = DAE.VARIABLE(), connectorType = DAE.FLOW()) := inElement;
end isFlowVar;

public function isFlow
  input DAE.ConnectorType inFlow;
  output Boolean outIsFlow;
algorithm
  outIsFlow := match inFlow
    case DAE.FLOW() then true;
    else false;
  end match;
end isFlow;

public function isStream
  input DAE.ConnectorType inStream;
  output Boolean outIsStream;
algorithm
  outIsStream := match inStream
    case DAE.STREAM() then true;
    else false;
  end match;
end isStream;

public function isOutputVar
"Succeeds if Element is an output variable."
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(kind = DAE.VARIABLE(),direction = DAE.OUTPUT()) then true;
    else false;
  end match;
end isOutputVar;

public function isOutputElement
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(direction = DAE.OUTPUT()) then true;
    else false;
  end match;
end isOutputElement;

public function isProtectedVar
"Succeeds if Element is a protected variable."
  input DAE.Element inElement;
  output Boolean b;
algorithm
  b := match inElement
    case DAE.VAR(protection=DAE.PROTECTED()) then true;
    else false;
  end match;
end isProtectedVar;

public function isPublicVar "
  Succeeds if Element is a public variable.
"
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(protection=DAE.PUBLIC()) then true;
    else false;
  end match;
end isPublicVar;

public function isBidirElement
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(direction = DAE.BIDIR()) then true;
    else false;
  end match;
end isBidirElement;

public function isInputVar "
  Succeeds if Element is an input variable.
"
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(kind = DAE.VARIABLE(),direction = DAE.INPUT()) then true;
    else false;
  end match;
end isInputVar;

public function isInput "
  Succeeds if Element is an input .
"
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(direction = DAE.INPUT()) then true;
    else false;
  end match;
end isInput;

public function isNotVar
  "Returns true if the element is not a variable, otherwise false."
  input DAE.Element e;
  output Boolean outMatch;
algorithm
  outMatch := match e
    case DAE.VAR(__) then false;
    else true;
  end match;
end isNotVar;

public function isVar
  "Returns true if the element is a variable, otherwise false."
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.VAR(__) then true;
    else false;
  end match;
end isVar;

public function isAlgorithm "author: LS
  Succeeds if Element is an algorithm."
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.ALGORITHM(__) then true;
    else false;
  end match;
end isAlgorithm;

public function isStmtAssert" outputs true if the stmt is an assert.
author:Waurich TUD 2014-04"
  input DAE.Statement stmt;
  output Boolean b;
algorithm
  b := match stmt
    case DAE.STMT_ASSERT(__) then true;
    else false;
  end match;
end isStmtAssert;

public function isStmtReturn" outputs true if the stmt is a return.
author:Waurich TUD 2014-04"
  input DAE.Statement stmt;
  output Boolean b;
algorithm
  b := match stmt
    case DAE.STMT_RETURN(__) then true;
    else false;
  end match;
end isStmtReturn;

public function isStmtTerminate" outputs true if the stmt is a terminate.
author:Waurich TUD 2014-04"
  input DAE.Statement stmt;
  output Boolean b;
algorithm
  b := match stmt
    case DAE.STMT_TERMINATE(__) then true;
    else false;
  end match;
end isStmtTerminate;

public function isComplexEquation "author: LS
  Succeeds if Element is an complex equation."
  input DAE.Element inElement;
  output Boolean outMatch;
algorithm
  outMatch := match inElement
    case DAE.COMPLEX_EQUATION(__) then true;
    else false;
  end match;
end isComplexEquation;

public function getVariableBindingsStr "
  This function takes a `DAE.Element\' list and returns a comma separated
  string of variable bindings.
  E.g. model A Real x=1; Real y=2; end A; => \"1,2\"
"
  input list<DAE.Element> elts;
  output String str;
protected
  list<DAE.Element> varlst, els;
algorithm
  str := match elts
    case {DAE.COMP(dAElist = els)} then getVariableBindingsStr(els);
    else
     algorithm
       varlst := getVariableList(elts);
       str := getBindingsStr(varlst);
     then str;
  end match;
end getVariableBindingsStr;

protected function getVariableList "
  Return all variables from an Element list.
"
  input list<DAE.Element> inElementLst;
  output list<DAE.Element> outElementLst;
algorithm
  /* adrpo: filter out records! */
  outElementLst := list(e for e guard match e
      case DAE.VAR(ty = DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(_))) then false;
      case DAE.VAR() then true;
      else false;
    end match in inElementLst);
end getVariableList;

public function getVariableType
"function: getVariableType
  Return the type of a variable, otherwise fails.
"
  input DAE.Element inElement;
  output DAE.Type outType;
algorithm
  outType := match inElement
    local
      DAE.Type tp;

    case DAE.VAR(ty = tp) then tp;

    else fail();
  end match;
end getVariableType;

protected function getBindingsStr "
  Retrive the bindings from a list of Elements and output to a string.
"
  input list<DAE.Element> inElementLst;
  output String outString;
algorithm
  outString:=
  match inElementLst
    local
      String expstr,s3,s4,str,s1,s2;
      DAE.Exp e;
      list<DAE.Element> lst;
    case (DAE.VAR(binding = SOME(e)))::(lst as (_::_))
      algorithm
        expstr := ExpressionBasics.printExpStr(e);
        s3 := stringAppend(expstr, ",");
        s4 := getBindingsStr(lst);
        str := stringAppend(s3, s4);
      then
        str;
    case (DAE.VAR(binding = NONE()))::(lst as (_::_))
      algorithm
        s1 := "-,";
        s2 := getBindingsStr(lst);
        str := stringAppend(s1, s2);
      then
        str;
    case {(DAE.VAR(binding = SOME(e)))}
      algorithm
        str := ExpressionBasics.printExpStr(e);
      then
        str;
    case {(DAE.VAR(binding = NONE()))} then "";
  end match;
end getBindingsStr;

public function replaceCrefInVar "
Author BZ
 Function for updating the Component Ref of the Var"
  input DAE.ComponentRef newCr;
  input DAE.Element inelem;
  output DAE.Element outelem;
algorithm
  outelem := match inelem
    local
      DAE.VarKind a2;
      DAE.VarDirection a3; DAE.VarParallelism prl;
      DAE.VarVisibility a4;
      DAE.Type a5; DAE.InstDims a7; DAE.ConnectorType ct;
      Option<DAE.Exp> a6;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> a11;
      Option<SCode.Comment> a12; Absyn.InnerOuter a13;
      Boolean e;

    case DAE.VAR(_,a2,a3,prl,a4,a5,a6,a7,ct,source,a11,a12,a13,e)
      then DAE.VAR(newCr,a2,a3,prl,a4,a5,a6,a7,ct,source,a11,a12,a13,e);
  end match;
end replaceCrefInVar;

public function replaceTypeInVar "
Author BZ
 Function for updating the Type of the Var"
  input DAE.Type newType;
  input DAE.Element inelem;
  output DAE.Element outelem;
algorithm
  outelem := match inelem
    local
      DAE.ComponentRef a1; DAE.VarKind a2;
      DAE.VarDirection a3; DAE.VarParallelism prl;
      DAE.VarVisibility a4;
      DAE.InstDims a7; DAE.ConnectorType ct;
      Option<DAE.Exp> a6;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> a11;
      Option<SCode.Comment> a12; Absyn.InnerOuter a13;
      Boolean e;

    case DAE.VAR(a1,a2,a3,prl,a4,_,a6,a7,ct,source,a11,a12,a13,e)
      then DAE.VAR(a1,a2,a3,prl,a4,newType,a6,a7,ct,source,a11,a12,a13,e);
  end match;
end replaceTypeInVar;

public function replaceCrefandTypeInVar "
Author BZ
 Function for updating the Component Ref and the Type of the Var"
  input DAE.ComponentRef newCr;
  input DAE.Type newType;
  input DAE.Element inelem;
  output DAE.Element outelem;
algorithm
  outelem := match inelem
    local
      DAE.VarKind a2;
      DAE.VarDirection a3; DAE.VarParallelism prl;
      DAE.VarVisibility a4;
      DAE.InstDims a7; DAE.ConnectorType ct;
      Option<DAE.Exp> a6;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> a11;
      Option<SCode.Comment> a12; Absyn.InnerOuter a13;
      Boolean e;

    case DAE.VAR(_,a2,a3,prl,a4,_,a6,a7,ct,source,a11,a12,a13,e)
      algorithm
        outelem := DAE.VAR(newCr,a2,a3,prl,a4,newType,a6,a7,ct,source,a11,a12,a13,e);
      then outelem;
  end match;
end replaceCrefandTypeInVar;


public function replaceBindungInVar "
Author BZ
 Function for updating the Component Ref of the Var"
  input DAE.Exp newBindung;
  input DAE.Element inelem;
  output DAE.Element outelem;
algorithm
  outelem := match inelem
    local
      DAE.ComponentRef a1; DAE.VarKind a2;
      DAE.VarDirection a3; DAE.VarParallelism prl;
      DAE.VarVisibility a4;
      DAE.Type a5; DAE.InstDims a7; DAE.ConnectorType ct;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> a11;
      Option<SCode.Comment> a12; Absyn.InnerOuter a13;
      Boolean e;

    case DAE.VAR(a1,a2,a3,prl,a4,a5,_,a7,ct,source,a11,a12,a13,e)
      then DAE.VAR(a1,a2,a3,prl,a4,a5,SOME(newBindung),a7,ct,source,a11,a12,a13,e);
  end match;
end replaceBindungInVar;

public function getNamedFunction "Return the FUNCTION with the given name. Fails if not found."
  input Absyn.Path path;
  input AvlTreePathFunction.Tree functions;
  output DAE.Function outElement;
algorithm
  outElement := matchcontinue functions
    local
      String msg;

    case _ then Util.getOption(AvlTreePathFunction.get(functions, path));
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        msg := stringDelimitList(List.mapMap(getFunctionList(functions), functionName, AbsynUtil.pathStringDefault), "\n  ");
        msg := "DAEUtil.getNamedFunction failed: " + AbsynUtil.pathString(path) + "\nThe following functions were part of the cache:\n  " + msg;
        // Error.addMessage(Error.INTERNAL_ERROR,{msg});
        Debug.traceln(msg);
      then
        fail();
  end matchcontinue;
end getNamedFunction;

public function getFunctionVisibility
  input DAE.Function fn;
  output SCode.Visibility visibility;
algorithm
  visibility := match fn
    case DAE.FUNCTION(visibility = visibility) then visibility;
    else SCode.PUBLIC();
  end match;
end getFunctionVisibility;

public function getFunctionElements
  input DAE.Function fn;
  output list<DAE.Element> els;
algorithm
  els := match fn
    local
      list<DAE.Element> elements;
    case DAE.FUNCTION(functions = (DAE.FUNCTION_DEF(body = elements)::_)) then elements;
    case DAE.FUNCTION(functions = (DAE.FUNCTION_EXT(body = elements)::_)) then elements;
    case DAE.RECORD_CONSTRUCTOR() then {};
  end match;
end getFunctionElements;

public function getFunctionType
  input DAE.Function fn;
  output DAE.Type outType;
algorithm
  outType := match fn
    local
    case DAE.FUNCTION(type_ = outType) then outType;
    case DAE.FUNCTION(type_ = outType) then outType;
    case DAE.RECORD_CONSTRUCTOR(type_ = outType) then outType;
  end match;
end getFunctionType;

public function getFunctionImpureAttribute
  input DAE.Function fn;
  output Boolean outImpure;
algorithm
  outImpure := match fn
    local
    case DAE.FUNCTION(isImpure = outImpure) then outImpure;
  end match;
end getFunctionImpureAttribute;

public function getFunctionInlineType
  input DAE.Function fn;
  output DAE.InlineType outInlineType;
algorithm
  outInlineType := match fn
    local
    case DAE.FUNCTION(inlineType = outInlineType) then outInlineType;
  end match;
end getFunctionInlineType;

public function getFunctionInputVars
  input DAE.Function fn;
  output list<DAE.Element> outEls;
protected
  list<DAE.Element> elements;
algorithm
  elements := getFunctionElements(fn);
  outEls := List.filterOnTrue(elements, isInputVar);
end getFunctionInputVars;

public function getFunctionOutputVars
  input DAE.Function fn;
  output list<DAE.Element> outEls;
protected
  list<DAE.Element> elements;
algorithm
  elements := getFunctionElements(fn);
  outEls := List.filterOnTrue(elements, isOutputElement);
end getFunctionOutputVars;

public function getFunctionProtectedVars
  input DAE.Function fn;
  output list<DAE.Element> outEls;
protected
  list<DAE.Element> elements;
algorithm
  elements := getFunctionElements(fn);
  outEls := List.filterOnTrue(elements, isProtectedVar);
end getFunctionProtectedVars;

public function getFunctionAlgorithmStmts
  input DAE.Function fn;
  output list<DAE.Statement> bodyStmts;
protected
  list<DAE.Element> elements;
algorithm
  elements := getFunctionElements(fn);
  bodyStmts := List.mapFlat(List.filterOnTrue(elements, isAlgorithm), getStatement);
end getFunctionAlgorithmStmts;

public function getStatement
  input DAE.Element inElement;
  output list<DAE.Statement> outStatements;
algorithm
  outStatements:=
  match inElement
    local
      list<DAE.Statement> stmts;
    case DAE.ALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(statementLst = stmts))
    then
      stmts;
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("- Differentiatte.getStatement failed\n");
      then
        fail();
  end match;
end getStatement;

public function getTupleSize "gets the size of a DAE.TUPLE"
  input DAE.Exp inExp;
  output Integer size;
algorithm
  size := match inExp
    local
      list<DAE.Exp> exps;
    case DAE.TUPLE(exps)
      algorithm
        size := listLength(exps);
        then
          size;
    else
      then
        0;
  end match;
end getTupleSize;

public function getTupleExps "gets the list<DAE.Exp> of a DAE.TUPLE or the list of the exp if its not a tuple"
  input DAE.Exp inExp;
  output list<DAE.Exp> exps;
algorithm
  exps := match inExp
    local
    case DAE.TUPLE(exps)
        then
          exps;
    else
      then
        {inExp};
  end match;
end getTupleExps;

protected function crefToExp "
  Makes an expression from a ComponentRef.
"
  input DAE.ComponentRef inComponentRef;
  output DAE.Exp outExp;
algorithm
  outExp:= Expression.makeCrefExp(inComponentRef,DAE.T_UNKNOWN_DEFAULT);
end crefToExp;

// helper functions for traverseDAE
protected function traverseDAEOptExp "author: BZ, 2008-12
  Traverse an optional expression, helper function for traverseDAE"
  input Option<DAE.Exp> oexp;
  input FuncExpType func;
  input Type_a iextraArg;
  output Option<DAE.Exp> ooexp;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (ooexp,oextraArg) := match(oexp, iextraArg)
    local
      DAE.Exp e;
      Type_a extraArg;

    case(NONE(), extraArg) then (NONE(),extraArg);

    case(SOME(e), extraArg)
      algorithm
        (e,extraArg) := func(e,extraArg);
      then
        (SOME(e),extraArg);
  end match;
end traverseDAEOptExp;

protected function traverseDAEExpList "author: BZ, 2008-12
  Traverse an list of expressions, helper function for traverseDAE"
  input list<DAE.Exp> iexps;
  input FuncExpType func;
  input Type_a iextraArg;
  output list<DAE.Exp> oexps;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (oexps,oextraArg) := match(iexps, iextraArg)
    local
      DAE.Exp e;
      Type_a extraArg;
      list<DAE.Exp> exps;

    case({}, extraArg) then ({},extraArg);

    case(e::exps, extraArg)
      algorithm
        (e,extraArg) := func(e,extraArg);
        (oexps,extraArg) := traverseDAEExpList(exps,func,extraArg);
      then
        (e::oexps,extraArg);
  end match;
end traverseDAEExpList;

protected function traverseDAEList "author: BZ, 2008-12
  Helper function for traverseDAE, traverses a list of dae element list."
  input list<list<DAE.Element>> idaeList;
  input FuncExpType func;
  input Type_a iextraArg;
  output list<list<DAE.Element>> traversedDaeList;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (traversedDaeList,oextraArg) := match(idaeList, iextraArg)
    local
      list<DAE.Element> branch,branch2;
      list<list<DAE.Element>> recRes,daeList;
      Type_a extraArg;

    case({}, extraArg) then ({},extraArg);

    case(branch::daeList, extraArg)
      algorithm
        (branch2,extraArg) := traverseDAEElementList(branch,func,extraArg);
        (recRes,extraArg) := traverseDAEList(daeList,func,extraArg);
      then
        (branch2::recRes,extraArg);
  end match;
end traverseDAEList;

public function getFunctionList
  input AvlTreePathFunction.Tree ft;
  input Boolean failOnError=false;
  output list<DAE.Function> fns;
protected
  list<tuple<AvlTreePathFunction.Key,AvlTreePathFunction.Value>> lst, lstInvalid;
  String str;
algorithm
  try
    fns := List.map(AvlTreePathFunction.listValues(ft), Util.getOption);
  else
    lst := AvlTreePathFunction.toList(ft);
    lstInvalid := List.select(lst, isInvalidFunctionEntry);
    str := stringDelimitList(list(AbsynUtil.pathString(p) for p in List.map(lstInvalid, Util.tuple21)), "\n ");
    str := "\n " + str + "\n";
    Error.addMessage(Error.NON_INSTANTIATED_FUNCTION, {str});
    if failOnError then
      fail();
    end if;
    fns := List.mapMap(List.select(lst, isValidFunctionEntry), Util.tuple22, Util.getOption);
  end try;
end getFunctionList;

protected function isInvalidFunctionEntry
  input tuple<AvlTreePathFunction.Key,AvlTreePathFunction.Value> tpl;
  output Boolean b;
algorithm
  b := match tpl
    case (_,NONE()) then true;
    else false;
  end match;
end isInvalidFunctionEntry;

protected function isValidFunctionEntry
  input tuple<AvlTreePathFunction.Key,AvlTreePathFunction.Value> tpl;
  output Boolean b;
algorithm
  b := not isInvalidFunctionEntry(tpl);
end isValidFunctionEntry;

public function traverseDAE<ArgT>
  "This function traverses all dae exps.
   NOTE, it also traverses DAE.VAR(componenname) as an expression."
  input output DAE.DAElist dae;
  input output AvlTreePathFunction.Tree functionTree;
  input FuncExpType func;
  input output ArgT arg;

  partial function FuncExpType
    input output DAE.Exp exp;
    input output ArgT arg;
  end FuncExpType;
protected
  list<DAE.Element> el;
algorithm
  (el, arg) := traverseDAEElementList(dae.elementLst, func, arg);
  dae.elementLst := el;
  (functionTree, arg) := AvlTreePathFunction.mapFold(functionTree,
    function traverseDAEFuncHelper(func = func), arg);
end traverseDAE;

protected function traverseDAEFuncHelper<ArgT>
  "Helper function to traverseDae. Traverses the functions."
  input AvlTreePathFunction.Key key;
  input output AvlTreePathFunction.Value value;
  input FuncExpType func;
  input output ArgT arg;

  partial function FuncExpType
    input output DAE.Exp exp;
    input output ArgT arg;
  end FuncExpType;
algorithm
  (value,arg) := match value
    local
      DAE.Function daeFunc1,daeFunc2;
    case SOME(daeFunc1)
      algorithm
        (daeFunc2,arg) := traverseDAEFunc(daeFunc1,func,arg);
      then (if referenceEq(daeFunc1,daeFunc2) then value else SOME(daeFunc2),arg);
    case NONE()
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("- DAEUtil.traverseDAEFuncLst failed: " + AbsynUtil.pathString(key));
      then fail();
  end match;
end traverseDAEFuncHelper;

public function traverseDAEFunctions<ArgT>
  "Traverses the functions.
   Note: Only calls the top-most expressions. If you need to also traverse the
   expression, use an extra helper function."
  input output list<DAE.Function> functions;
  input FuncExpType func;
  input output ArgT arg;

  partial function FuncExpType
    input output DAE.Exp exp;
    input output ArgT arg;
  end FuncExpType;
algorithm
  (functions, arg) := List.mapFold(functions,
    function traverseDAEFunc(func = func), arg);
end traverseDAEFunctions;

protected function traverseDAEFunc<ArgT>
  input output DAE.Function daeFunction;
  input FuncExpType func;
  input output ArgT arg;

  partial function FuncExpType
    input output DAE.Exp exp;
    input output ArgT arg;
  end FuncExpType;
algorithm
  () := match daeFunction
    local
      DAE.FunctionDefinition fdef;
      list<DAE.FunctionDefinition> rest_defs;
      list<DAE.Element> el;

    case DAE.FUNCTION(functions = (fdef as DAE.FUNCTION_DEF()) :: rest_defs)
      algorithm
        (el, arg) := traverseDAEElementList(fdef.body, func, arg);

        if not referenceEq(fdef.body, el) then
          fdef.body := el;
          daeFunction.functions := fdef :: rest_defs;
        end if;
      then
        ();

    case DAE.FUNCTION(functions = (fdef as DAE.FUNCTION_EXT()) :: rest_defs)
      algorithm
        (el, arg) := traverseDAEElementList(fdef.body, func, arg);

        if not referenceEq(fdef.body, el) then
          fdef.body := el;
          daeFunction.functions := fdef :: rest_defs;
        end if;
      then
        ();

    case DAE.RECORD_CONSTRUCTOR() then ();
  end match;
end traverseDAEFunc;

public function traverseDAEElementList<ArgT>
  "author: BZ, 2008-12, adrpo, 2010-12
   This function traverses all dae exps.
   NOTE, it also traverses DAE.VAR(componenname) as an expression."
  input output list<DAE.Element> elements;
  input FuncExpType func;
  input output ArgT arg;

  partial function FuncExpType
    input output DAE.Exp exp;
    input output ArgT arg;
  end FuncExpType;
algorithm
  (elements, arg) := List.mapFold(elements,
    function traverseDAEElement(func = func), arg);
end traverseDAEElementList;

protected function traverseDAEElement<ArgT>
  "author: adrpo, 2010-12
   This function is a tail recursive function that traverses all dae exps.
   NOTE, it also traverses DAE.VAR(componenname) as an expression."
  input output DAE.Element element;
  input FuncExpType func;
  input output ArgT arg;

  partial function FuncExpType
    input output DAE.Exp exp;
    input output ArgT arg;
  end FuncExpType;
algorithm
  () := match element
    local
      DAE.Exp e1, e2, e3, new_e1, new_e2, new_e3;
      DAE.ComponentRef cr1, cr2, new_cr1, new_cr2;
      list<DAE.Element> el, new_el;
      list<list<DAE.Element>> eqll, new_eqll;
      DAE.Element e, new_e;
      list<DAE.Statement> stmts, new_stmts;
      list<DAE.Exp> expl, new_expl;
      Option<DAE.Exp> binding, new_binding;
      Option<DAE.VariableAttributes> attr, new_attr;
      list<DAE.Var> varLst;
      DAE.Binding daebinding, new_daebinding;
      Boolean changed;
      DAE.Type new_ty;

    case DAE.VAR(componentRef = cr1, binding = binding,
        variableAttributesOption = attr)
      algorithm
        (e1, arg) := func(Expression.crefExp(cr1), arg);

        if Expression.isCref(e1) then
          new_cr1 := Expression.expCref(e1);
          if not referenceEq(cr1, new_cr1) then
            element.componentRef := new_cr1;
          end if;
        end if;

        element.dims := list(match d
            case DAE.DIM_EXP(e1)
              algorithm
                (new_e1, arg) := func(e1, arg);
              then
                if referenceEq(e1, new_e1) then d else DAE.DIM_EXP(new_e1);
            else d;
          end match for d in element.dims);

        new_ty := match ty as element.ty
          case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD())
          algorithm
            changed := false;
            varLst := list(
            match v
              case DAE.TYPES_VAR(binding=daebinding as DAE.EQBOUND())
              algorithm
                (e2,arg) := func(daebinding.exp, arg);
                if not referenceEq(daebinding.exp, e2) then
                  daebinding := DAE.EQBOUND(e2,NONE(),daebinding.constant_,daebinding.source);
                  v.binding := daebinding;
                  changed := true;
                end if;
              then v;
              case DAE.TYPES_VAR(binding=daebinding as DAE.VALBOUND())
              algorithm
                e1 := ValuesUtil.valueExp(daebinding.valBound);
                (e2,arg) := func(e1, arg);
                if not referenceEq(e1, e2) then
                  new_daebinding := DAE.EQBOUND(e2,NONE(),DAE.C_CONST(),daebinding.source);
                  v.binding := new_daebinding;
                  changed := true;
                end if;
              then v;
              else v;
            end match
            for v in ty.varLst
            );
            if not referenceEq(varLst, ty.varLst) then
              ty.varLst := varLst;
            end if;
          then ty;
          else ty;
        end match;

        if not referenceEq(element.ty, new_ty) then element.ty := new_ty; end if;

        (new_binding, arg) := traverseDAEOptExp(binding, func, arg);
        if not referenceEq(binding, new_binding) then element.binding := new_binding; end if;
        (new_attr, arg) := traverseDAEVarAttr(attr, func, arg);
        if not referenceEq(attr, new_attr) then
          element.variableAttributesOption := new_attr;
        end if;
      then
        ();

    case DAE.DEFINE(componentRef = cr1, exp = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.exp := new_e1; end if;
        (DAE.CREF(new_cr1), arg) := func(Expression.crefExp(cr1), arg);
        if not referenceEq(cr1, new_cr1) then element.componentRef := new_cr1; end if;
      then
        ();

    case DAE.INITIALDEFINE(componentRef = cr1, exp = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.exp := new_e1; end if;
        (DAE.CREF(new_cr1), arg) := func(Expression.crefExp(cr1), arg);
        if not referenceEq(cr1, new_cr1) then element.componentRef := new_cr1; end if;
      then
        ();

    case DAE.EQUEQUATION(cr1 = cr1, cr2 = cr2)
      algorithm
        (DAE.CREF(new_cr1), arg) := func(Expression.crefExp(cr1), arg);
        (DAE.CREF(new_cr2), arg) := func(Expression.crefExp(cr2), arg);
        if not referenceEq(cr1, new_cr1) or not referenceEq(cr2, new_cr2) then
          element := DAE.EQUEQUATION(new_cr1, new_cr2, element.source);
        end if;
      then
        ();

    case DAE.EQUATION(exp = e1, scalar = e2)
      algorithm
        (new_e1, arg) := func(e1, arg);
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e1, new_e1) or not referenceEq(e2, new_e2) then
          element := DAE.EQUATION(new_e1, new_e2, element.source);
        end if;
      then
        ();

    case DAE.INITIALEQUATION(exp1 = e1, exp2 = e2)
      algorithm
        (new_e1, arg) := func(e1, arg);
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e1, new_e1) or not referenceEq(e2, new_e2) then
          element := DAE.INITIALEQUATION(new_e1, new_e2, element.source);
        end if;
      then
        ();

    case DAE.COMPLEX_EQUATION(lhs = e1, rhs = e2)
      algorithm
        (new_e1, arg) := func(e1, arg);
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e1, new_e1) or not referenceEq(e2, new_e2) then
          element := DAE.COMPLEX_EQUATION(new_e1, new_e2, element.source);
        end if;
      then
        ();

    case DAE.INITIAL_COMPLEX_EQUATION(lhs = e1, rhs = e2)
      algorithm
        (new_e1, arg) := func(e1, arg);
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e1, new_e1) or not referenceEq(e2, new_e2) then
          element := DAE.INITIAL_COMPLEX_EQUATION(new_e1, new_e2, element.source, element.origin);
        end if;
      then
        ();

    case DAE.ARRAY_EQUATION(exp = e1, array = e2)
      algorithm
        (new_e1, arg) := func(e1, arg);
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e1, new_e1) or not referenceEq(e2, new_e2) then
          element := DAE.ARRAY_EQUATION(element.dimension, new_e1, new_e2, element.source);
        end if;
      then
        ();

    case DAE.INITIAL_ARRAY_EQUATION(exp = e1, array = e2)
      algorithm
        (new_e1, arg) := func(e1, arg);
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e1, new_e1) or not referenceEq(e2, new_e2) then
          element := DAE.INITIAL_ARRAY_EQUATION(element.dimension, new_e1, new_e2, element.source, element.origin);
        end if;
      then
        ();

    case DAE.WHEN_EQUATION(condition = e1, equations = el)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.condition := new_e1; end if;
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.equations := new_el; end if;

        if isSome(element.elsewhen_) then
          SOME(e) := element.elsewhen_;
          (new_e, arg) := traverseDAEElement(e, func, arg);
          if not referenceEq(e, new_e) then element.elsewhen_ := SOME(new_e); end if;
        end if;
      then
        ();

    case DAE.FOR_EQUATION(range = e1, equations = el)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.range := new_e1; end if;
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.equations := new_el; end if;
      then
        ();

    case DAE.INITIAL_FOR_EQUATION(range = e1, equations = el)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.range := new_e1; end if;
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.equations := new_el; end if;
      then
        ();

    case DAE.COMP(dAElist = el)
      algorithm
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.dAElist := new_el; end if;
      then
        ();

    case DAE.EXTOBJECTCLASS() then ();

    case DAE.ASSERT(condition = e1, message = e2, level = e3)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.condition := new_e1; end if;
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e2, new_e2) then element.message := new_e2; end if;
        (new_e3, arg) := func(e3, arg);
        if not referenceEq(e3, new_e3) then element.level := new_e3; end if;
      then
        ();

    case DAE.INITIAL_ASSERT(condition = e1, message = e2, level = e3)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.condition := new_e1; end if;
        (new_e2, arg) := func(e2, arg);
        if not referenceEq(e2, new_e2) then element.message := new_e2; end if;
        (new_e3, arg) := func(e3, arg);
        if not referenceEq(e3, new_e3) then element.level := new_e3; end if;
      then
        ();

    case DAE.TERMINATE(message = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.message := new_e1; end if;
      then
        ();

    case DAE.INITIAL_TERMINATE(message = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.message := new_e1; end if;
      then
        ();

    case DAE.NORETCALL(exp = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.exp := new_e1; end if;
      then
        ();

    case DAE.INITIAL_NORETCALL(exp = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.exp := new_e1; end if;
      then
        ();

    case DAE.REINIT(componentRef = cr1, exp = e1)
      algorithm
        (new_e1, arg) := func(e1, arg);
        if not referenceEq(e1, new_e1) then element.exp := new_e1; end if;
        (DAE.CREF(new_cr1), arg) := func(Expression.crefExp(cr1), arg);
        if not referenceEq(cr1, new_cr1) then element.componentRef := new_cr1; end if;
      then
        ();

    case DAE.ALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(stmts))
      algorithm
        (new_stmts, arg) := traverseDAEEquationsStmts(stmts, func, arg);
        if not referenceEq(stmts, new_stmts) then
          element.algorithm_ := DAE.ALGORITHM_STMTS(new_stmts);
        end if;
      then
        ();

    case DAE.INITIALALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(stmts))
      algorithm
        (new_stmts, arg) := traverseDAEEquationsStmts(stmts, func, arg);
        if not referenceEq(stmts, new_stmts) then
          element.algorithm_ := DAE.ALGORITHM_STMTS(new_stmts);
        end if;
      then
        ();

    case DAE.CONSTRAINT(constraints = DAE.CONSTRAINT_EXPS(expl))
      algorithm
        (new_expl, arg) := traverseDAEExpList(expl, func, arg);
        if not referenceEq(expl, new_expl) then
          element.constraints := DAE.CONSTRAINT_EXPS(new_expl);
        end if;
      then
        ();

    case DAE.CLASS_ATTRIBUTES() then ();

    case DAE.IF_EQUATION(condition1 = expl, equations2 = eqll, equations3 = el)
      algorithm
        (new_expl, arg) := traverseDAEExpList(expl, func, arg);
        if not referenceEq(expl, new_expl) then element.condition1 := new_expl; end if;
        (new_eqll, arg) := traverseDAEList(eqll, func, arg);
        if not referenceEq(eqll, new_eqll) then element.equations2 := new_eqll; end if;
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.equations3 := new_el; end if;
      then
        ();

    case DAE.INITIAL_IF_EQUATION(condition1 = expl, equations2 = eqll, equations3 = el)
      algorithm
        (new_expl, arg) := traverseDAEExpList(expl, func, arg);
        if not referenceEq(expl, new_expl) then element.condition1 := new_expl; end if;
        (new_eqll, arg) := traverseDAEList(eqll, func, arg);
        if not referenceEq(eqll, new_eqll) then element.equations2 := new_eqll; end if;
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.equations3 := new_el; end if;
      then
        ();

    case DAE.FLAT_SM(dAElist = el)
      algorithm
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.dAElist := new_el; end if;
      then
        ();

    case DAE.SM_COMP(dAElist = el)
      algorithm
        (new_el, arg) := traverseDAEElementList(el, func, arg);
        if not referenceEq(el, new_el) then element.dAElist := new_el; end if;
      then
        ();

    case DAE.COMMENT()
      then ();
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR,
          {"DAEUtil.traverseDAEElement not implemented correctly for element: " +
           DAEDump.dumpElementsStr({element})});
      then
        fail();

  end match;
end traverseDAEElement;

protected uniontype TraverseStatementsOptions
  record TRAVERSE_ALL
  end TRAVERSE_ALL;
  record TRAVERSE_RHS_ONLY
  end TRAVERSE_RHS_ONLY;
end TraverseStatementsOptions;

public function traverseDAEEquationsStmts "Traversing of DAE.Statement."
  input list<DAE.Statement> inStmts;
  input FuncExpType func;
  input Type_a iextraArg;
  output list<DAE.Statement> outStmts;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (outStmts,oextraArg) := traverseDAEEquationsStmtsList(inStmts,func,TRAVERSE_ALL(),iextraArg);
end traverseDAEEquationsStmts;

public function traverseDAEEquationsStmtsRhsOnly "Traversing of DAE.Statement. Only rhs expressions are replaced, keeping lhs intact."
  input list<DAE.Statement> inStmts;
  input FuncExpType func;
  input Type_a iextraArg;
  output list<DAE.Statement> outStmts;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (outStmts,oextraArg) := traverseDAEEquationsStmtsList(inStmts,func,TRAVERSE_RHS_ONLY(),iextraArg);
end traverseDAEEquationsStmtsRhsOnly;

protected function traverseDAEEquationsStmtsList "Traversing of DAE.Statement."
  input list<DAE.Statement> inStmts;
  input FuncExpType func;
  input TraverseStatementsOptions opt;
  input Type_a iextraArg;
  output list<DAE.Statement> outStmts;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
protected
  list<list<DAE.Statement>> outStmtsLst;
  Boolean b;
algorithm
  (outStmtsLst,oextraArg) := List.map2Fold(inStmts,traverseDAEEquationsStmtsWork,func,opt,iextraArg);
  outStmts := List.flatten(outStmtsLst);
  b := List.allReferenceEq(inStmts,outStmts);
  outStmts := if b then inStmts else outStmts;
end traverseDAEEquationsStmtsList;

protected function traverseStatementsOptionsEvalLhs
  input DAE.Exp inExp;
  input Type_a inA;
  input FuncExpType func;
  input TraverseStatementsOptions opt;
  output DAE.Exp outExp;
  output Type_a outA;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (outExp,outA) := match opt
    case TRAVERSE_ALL()
      algorithm
        (outExp,outA) := func(inExp,inA);
      then (outExp,outA);
    else (inExp,inA);
  end match;
end traverseStatementsOptionsEvalLhs;

protected function traverseDAEEquationsStmtsWork "Handles the traversing of DAE.Statement."
  input DAE.Statement inStmt;
  input FuncExpType func;
  input TraverseStatementsOptions opt;
  input Type_a iextraArg;
  output list<DAE.Statement> outStmts;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (outStmts,oextraArg) := matchcontinue (inStmt, iextraArg)
    local
      DAE.Exp e_1,e_2,e,e2,e3,e_3;
      list<DAE.Exp> expl1,expl2;
      list<DAE.Statement> stmts,stmts1,stmts2;
      DAE.Type tp;
      DAE.Statement x,ew,ew_1;
      Boolean b1;
      String id1,str;
      DAE.ElementSource source;
      DAE.Else algElse,algElse1;
      Type_a extraArg;
      list<tuple<DAE.ComponentRef,SourceInfo>> loopPrlVars "list of parallel variables used/referenced in the parfor loop";
      list<DAE.ComponentRef> conditions;
      Boolean initialCall,b;
      list<tuple<DAE.ComponentRef, array<DAE.Exp>>> sub_iters;

    case (DAE.STMT_ASSIGN(type_ = tp,exp1 = e,exp = e2, source = source), extraArg)
      algorithm
        (e_1,extraArg) := traverseStatementsOptionsEvalLhs(e, extraArg, func, opt);
        (e_2,extraArg) := func(e2, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(e2,e_2) then inStmt else DAE.STMT_ASSIGN(tp,e_1,e_2,source);
      then (x::{},extraArg);

    case (DAE.STMT_TUPLE_ASSIGN(type_ = tp,expExpLst = expl1, exp = e, source = source), extraArg)
      algorithm
        (e_1, extraArg) := func(e, extraArg);
        (DAE.TUPLE(expl2), extraArg) := traverseStatementsOptionsEvalLhs(DAE.TUPLE(expl1), extraArg, func, opt);
        x := if referenceEq(e,e_1) and referenceEq(expl1,expl2) then inStmt else DAE.STMT_TUPLE_ASSIGN(tp,expl2,e_1,source);
      then (x::{},extraArg);

    case (DAE.STMT_ASSIGN_ARR(type_ = tp, lhs=e, exp = e2, source = source), extraArg)
      algorithm
        (e_2, extraArg) := func(e2, extraArg);
        (e_1, extraArg) := traverseStatementsOptionsEvalLhs(e, extraArg, func, opt);
        x := match e_1
          case DAE.CREF() then if referenceEq(e2,e_2) and referenceEq(e,e_1) then inStmt else DAE.STMT_ASSIGN_ARR(tp,e_1,e_2,source);
          else if referenceEq(e2,e_2) then inStmt else DAE.STMT_ASSIGN_ARR(tp,e,e_2,source);
        end match;
      then (x::{},extraArg);

    case (DAE.STMT_IF(exp=e,statementLst=stmts,else_ = algElse, source = source), extraArg)
      algorithm
        (algElse1,extraArg) := traverseDAEEquationsStmtsElse(algElse,func,opt,extraArg);
        (stmts2,extraArg) := traverseDAEEquationsStmtsList(stmts,func,opt,extraArg);
        (e_1,extraArg) := func(e, extraArg);
        (stmts1,b) := Algorithm.optimizeIf(e_1,stmts2,algElse1,source);
        stmts1 := if not b and referenceEq(e,e_1) and referenceEq(stmts,stmts2) and referenceEq(algElse,algElse1) then (inStmt::{}) else stmts1;
      then (stmts1,extraArg);

    case (DAE.STMT_FOR(type_=tp,iterIsArray=b1,iter=id1,range=e,statementLst=stmts, source = source, sub_iters=sub_iters), extraArg)
      algorithm
        (stmts2, extraArg) := traverseDAEEquationsStmtsList(stmts,func,opt,extraArg);
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(stmts,stmts2) then inStmt else DAE.STMT_FOR(tp,b1,id1,e_1,stmts2,source,sub_iters);
      then (x::{},extraArg);

    case (DAE.STMT_PARFOR(type_=tp,iterIsArray=b1,iter=id1,range=e,statementLst=stmts, loopPrlVars=loopPrlVars, source = source), extraArg)
      algorithm
        (stmts2, extraArg) := traverseDAEEquationsStmtsList(stmts,func,opt,extraArg);
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(stmts,stmts2) then inStmt else DAE.STMT_PARFOR(tp,b1,id1,e_1,stmts2,loopPrlVars,source);
      then (x::{},extraArg);

    case (DAE.STMT_WHILE(exp = e,statementLst=stmts, source = source), extraArg)
      algorithm
        (stmts2, extraArg) := traverseDAEEquationsStmtsList(stmts,func,opt,extraArg);
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(stmts,stmts2) then inStmt else DAE.STMT_WHILE(e_1,stmts2,source);
      then (x::{},extraArg);

    case (DAE.STMT_WHEN(exp=e,conditions=conditions,initialCall=initialCall,statementLst=stmts,elseWhen=NONE(),source=source), extraArg)
      algorithm
        (stmts2, extraArg) := traverseDAEEquationsStmtsList(stmts,func,opt,extraArg);
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(stmts,stmts2) then inStmt else DAE.STMT_WHEN(e_1,conditions,initialCall,stmts2,NONE(),source);
      then (x::{},extraArg);

    case (DAE.STMT_WHEN(exp=e,conditions=conditions,initialCall=initialCall,statementLst=stmts,elseWhen=SOME(ew),source=source), extraArg)
      algorithm
        ({ew_1}, extraArg) := traverseDAEEquationsStmtsList({ew},func,opt,extraArg);
        (stmts2, extraArg) := traverseDAEEquationsStmtsList(stmts,func,opt,extraArg);
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(ew,ew_1) and referenceEq(e,e_1) and referenceEq(stmts,stmts2) then inStmt else DAE.STMT_WHEN(e_1,conditions,initialCall,stmts2,SOME(ew_1),source);
      then (x::{},extraArg);

    case (DAE.STMT_ASSERT(cond = e, msg=e2, level=e3, source = source), extraArg)
      algorithm
        (e_1, extraArg) := func(e, extraArg);
        (e_2, extraArg) := func(e2, extraArg);
        (e_3, extraArg) := func(e3, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(e2,e_2) and referenceEq(e3,e_3) then inStmt else DAE.STMT_ASSERT(e_1,e_2,e_3,source);
      then (x::{},extraArg);

    case (DAE.STMT_TERMINATE(msg = e, source = source), extraArg)
      algorithm
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(e,e_1) then inStmt else DAE.STMT_TERMINATE(e_1,source);
      then (x::{},extraArg);

    case (DAE.STMT_REINIT(var = e,value=e2, source = source), extraArg)
      algorithm
        (e_1, extraArg) := func(e, extraArg);
        (e_2, extraArg) := func(e2, extraArg);
        x := if referenceEq(e,e_1) and referenceEq(e2,e_2) then inStmt else DAE.STMT_REINIT(e_1,e_2,source);
      then (x::{},extraArg);

    case (DAE.STMT_NORETCALL(exp = e, source = source), extraArg)
      algorithm
        (e_1, extraArg) := func(e, extraArg);
        x := if referenceEq(e,e_1) then inStmt else DAE.STMT_NORETCALL(e_1,source);
      then (x::{},extraArg);

    case (x as DAE.STMT_RETURN(), extraArg)
      then (x::{},extraArg);

    case (x as DAE.STMT_BREAK(), extraArg)
      then (x::{},extraArg);

    case (x as DAE.STMT_CONTINUE(), extraArg)
      then (x::{},extraArg);

    // MetaModelica extension. KS
    case (x, _)
      algorithm
        str := DAEDump.ppStatementStr(x);
        str := "DAEUtil.traverseDAEEquationsStmts not implemented correctly: " + str;
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then fail();
  end matchcontinue;
end traverseDAEEquationsStmtsWork;

protected function traverseDAEEquationsStmtsElse "Helper function for traverseDAEEquationsStmts"
  input DAE.Else inElse;
  input FuncExpType func;
  input TraverseStatementsOptions opt;
  input Type_a iextraArg;
  output DAE.Else outElse;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (outElse,oextraArg) := match(inElse, iextraArg)
  local
    DAE.Exp e,e_1;
    list<DAE.Statement> st,st_1;
    DAE.Else el,el_1;
    Type_a extraArg;
    Boolean b;
  case (DAE.NOELSE(), extraArg) then (DAE.NOELSE(),extraArg);
  case (DAE.ELSEIF(e,st,el), extraArg)
    algorithm
      (el_1,extraArg) := traverseDAEEquationsStmtsElse(el,func,opt,extraArg);
      (st_1,extraArg) := traverseDAEEquationsStmtsList(st,func,opt,extraArg);
      (e_1,extraArg) := func(e, extraArg);
      outElse := Algorithm.optimizeElseIf(e_1,st_1,el_1);
      b := referenceEq(el,el_1) and referenceEq(st,st_1) and referenceEq(e,e_1);
      outElse := if b then inElse else outElse;
    then (outElse,extraArg);
  case(DAE.ELSE(st), extraArg)
    algorithm
      (st_1,extraArg) := traverseDAEEquationsStmtsList(st,func,opt,extraArg);
      outElse := if referenceEq(st,st_1) then inElse else DAE.ELSE(st_1);
    then (outElse,extraArg);
end match;
end traverseDAEEquationsStmtsElse;

public function traverseDAEStmts
 "Author: BZ, 2008-12, wbraun 2012-09
  Traversing statemeant and provide current statement
  to FuncExptype
  Handles the traversing of DAE.Statement."
  input list<DAE.Statement> inStmts;
  input FuncExpType func;
  input Type_a iextraArg;
  output list<DAE.Statement> outStmts = {};
  output Type_a extraArg = iextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input DAE.Statement inStmt;
    input Type_a arg;
    output DAE.Exp outExp;
    output Type_a oarg;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
protected
  DAE.Exp e_1,e_2,e,e2,e3,e_3;
  list<DAE.Exp> expl1,expl2;
  list<DAE.Statement> stmts,stmts1,stmts2;
  DAE.Type tp;
  DAE.Statement ew;
  Boolean b1;
  String id1,str;
  DAE.ElementSource source;
  DAE.Else algElse;
  list<tuple<DAE.ComponentRef,SourceInfo>> loopPrlVars "list of parallel variables used/referenced in the parfor loop";
  list<DAE.ComponentRef> conditions;
  Boolean initialCall;
  list<tuple<DAE.ComponentRef, array<DAE.Exp>>> sub_iters;
algorithm
  for stmt in inStmts loop
    outStmts := matchcontinue stmt
      case DAE.STMT_ASSIGN(type_ = tp,exp1 = e2,exp = e, source = source)
        algorithm
          (e_1, extraArg) := func(e, stmt, extraArg);
          (e_2, extraArg) := func(e2, stmt, extraArg);
        then
          if referenceEq(e,e_1) and referenceEq(e2,e_2) then stmt :: outStmts else DAE.STMT_ASSIGN(tp,e_2,e_1,source)::outStmts;

      case DAE.STMT_TUPLE_ASSIGN(type_ = tp,expExpLst = expl1, exp = e, source = source)
        algorithm
          (e_1, extraArg) := func(e, stmt,  extraArg);
          (expl2, extraArg) := traverseDAEExpListStmt(expl1,func, stmt, extraArg);
        then
          if referenceEq(e,e_1) and referenceEq(expl2,expl1) then stmt :: outStmts else DAE.STMT_TUPLE_ASSIGN(tp,expl2,e_1,source)::outStmts;

      case DAE.STMT_ASSIGN_ARR(type_ = tp, lhs=e, exp = e2, source = source)
        algorithm
          (e_2, extraArg) := func(e2, stmt,  extraArg);
          try
            (e_1 as DAE.CREF(_,_), extraArg) := func(e,  stmt, extraArg);
          else
            // We need to pass this through because simplify/etc may scalarize the cref...
            e_1 := e;
          end try;
        then
          if referenceEq(e,e_1) and referenceEq(e2,e_2) then stmt :: outStmts else DAE.STMT_ASSIGN_ARR(tp,e_1,e_2,source)::outStmts;

      case DAE.STMT_IF(exp=e,statementLst=stmts,else_ = algElse, source = source)
        algorithm
          (algElse,extraArg) := traverseDAEStmtsElse(algElse,func, stmt, extraArg);
          (stmts2,extraArg) := traverseDAEStmts(stmts,func,extraArg);
          (e_1,extraArg) := func(e, stmt, extraArg);
          (stmts1,_) := Algorithm.optimizeIf(e_1,stmts2,algElse,source);
        then
          List.append_reverse(stmts1, outStmts);

      case DAE.STMT_FOR(type_=tp,iterIsArray=b1,iter=id1,range=e,statementLst=stmts, source = source, sub_iters=sub_iters)
        algorithm
          (stmts2, extraArg) := traverseDAEStmts(stmts,func,extraArg);
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          if referenceEq(e,e_1) and referenceEq(stmts,stmts2) then stmt :: outStmts else DAE.STMT_FOR(tp,b1,id1,e_1,stmts2,source,sub_iters)::outStmts;

      case DAE.STMT_PARFOR(type_=tp,iterIsArray=b1,iter=id1,range=e,statementLst=stmts, loopPrlVars=loopPrlVars, source = source)
        algorithm
          (stmts2, extraArg) := traverseDAEStmts(stmts,func,extraArg);
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          DAE.STMT_PARFOR(tp,b1,id1,e_1,stmts2,loopPrlVars,source)::outStmts;

      case DAE.STMT_WHILE(exp = e,statementLst=stmts, source = source)
        algorithm
          (stmts2, extraArg) := traverseDAEStmts(stmts,func,extraArg);
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          if referenceEq(e,e_1) and referenceEq(stmts,stmts2) then stmt :: outStmts else DAE.STMT_WHILE(e_1,stmts2,source)::outStmts;

      case DAE.STMT_WHEN(exp=e,conditions=conditions,initialCall=initialCall,statementLst=stmts,elseWhen=NONE(),source=source)
        algorithm
          (stmts2, extraArg) := traverseDAEStmts(stmts,func,extraArg);
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          DAE.STMT_WHEN(e_1,conditions,initialCall,stmts2,NONE(),source)::outStmts;

      case DAE.STMT_WHEN(exp=e,conditions=conditions,initialCall=initialCall,statementLst=stmts,elseWhen=SOME(ew),source=source)
        algorithm
          ({_}, extraArg) := traverseDAEStmts({ew},func,extraArg);
          (stmts2, extraArg) := traverseDAEStmts(stmts,func,extraArg);
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          DAE.STMT_WHEN(e_1,conditions,initialCall,stmts2,SOME(ew),source)::outStmts;

      case DAE.STMT_ASSERT(cond = e, msg=e2, level=e3, source = source)
        algorithm
          (e_1, extraArg) := func(e, stmt, extraArg);
          (e_2, extraArg) := func(e2, stmt, extraArg);
          (e_3, extraArg) := func(e3, stmt, extraArg);
        then
          if referenceEq(e,e_1) and referenceEq(e2,e_2) and referenceEq(e3,e_3) then stmt :: outStmts else DAE.STMT_ASSERT(e_1,e_2,e_3,source)::outStmts;

      case DAE.STMT_TERMINATE(msg = e, source = source)
        algorithm
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          if referenceEq(e,e_1) then stmt :: outStmts else DAE.STMT_TERMINATE(e_1,source)::outStmts;

      case DAE.STMT_REINIT(var = e,value=e2, source = source)
        algorithm
          (e_1, extraArg) := func(e, stmt, extraArg);
          (e_2, extraArg) := func(e2, stmt, extraArg);
        then
          if referenceEq(e,e_1) and referenceEq(e2,e_2) then stmt :: outStmts else DAE.STMT_REINIT(e_1,e_2,source)::outStmts;

      case DAE.STMT_NORETCALL(exp = e, source = source)
        algorithm
          (e_1, extraArg) := func(e, stmt, extraArg);
        then
          if referenceEq(e,e_1) then stmt :: outStmts else DAE.STMT_NORETCALL(e_1,source)::outStmts;

      case DAE.STMT_RETURN()
        algorithm
          (, extraArg) := func(DAE.ICONST(-1), stmt, extraArg); // Dummy argument, so we can traverse over statements without expressions
        then
          stmt::outStmts;

      case DAE.STMT_BREAK()
        algorithm
          (, extraArg) := func(DAE.ICONST(-1), stmt, extraArg); // Dummy argument, so we can traverse over statements without expressions
        then
          stmt::outStmts;

      case DAE.STMT_CONTINUE()
        algorithm
          (, extraArg) := func(DAE.ICONST(-1), stmt, extraArg); // Dummy argument, so we can traverse over statements without expressions
        then
          stmt::outStmts;

      else
        algorithm
          str := DAEDump.ppStatementStr(stmt);
          str := "DAEUtil.traverseDAEStmts not implemented correctly: " + str;
          Error.addMessage(Error.INTERNAL_ERROR, {str});
        then fail();
      end matchcontinue;
  end for;

  outStmts := listReverseInPlace(outStmts);
end traverseDAEStmts;

protected function traverseDAEStmtsElse "Helper function for traverseDAEEquationsStmts"
  input DAE.Else inElse;
  input FuncExpType func;
  input DAE.Statement istmt;
  input Type_a iextraArg;
  output DAE.Else outElse;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input DAE.Statement inStmt;
    input Type_a arg;
    output DAE.Exp outExp;
    output Type_a oarg;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (outElse,oextraArg) := match(inElse, iextraArg)
  local
    DAE.Exp e,e_1;
    list<DAE.Statement> st,st_1;
    DAE.Else el,el_1;
    Type_a extraArg;
  case (DAE.NOELSE(), extraArg) then (DAE.NOELSE(),extraArg);
  case (DAE.ELSEIF(e,st,el), extraArg)
    algorithm
      (el_1,extraArg) := traverseDAEStmtsElse(el,func,istmt,extraArg);
      (st_1,extraArg) := traverseDAEStmts(st,func,extraArg);
      (e_1,extraArg) := func(e, istmt, extraArg);
    then (Algorithm.optimizeElseIf(e_1,st_1,el_1),extraArg);
  case(DAE.ELSE(st), extraArg)
    algorithm
      (st_1,extraArg) := traverseDAEStmts(st,func,extraArg);
    then (DAE.ELSE(st_1),extraArg);
end match;
end traverseDAEStmtsElse;

protected function traverseDAEExpListStmt "
Author: BZ, 2008-12
Traverse an list of expressions, helper function for traverseDAE"
  input list<DAE.Exp> iexps;
  input FuncExpType func;
  input DAE.Statement istmt;
  input Type_a iextraArg;
  output list<DAE.Exp> oexps;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input DAE.Statement inStmt;
    input Type_a arg;
    output DAE.Exp outExp;
    output Type_a oarg;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (oexps,oextraArg) := match(iexps, iextraArg)
    local
      DAE.Exp e;
      Type_a extraArg;
      list<DAE.Exp> exps;

    case({}, extraArg) then ({},extraArg);

    case(e::exps, extraArg)
      algorithm
        (e,extraArg) := func(e, istmt, extraArg);
        (oexps,extraArg) := traverseDAEExpListStmt(exps, func, istmt, extraArg);
      then
        (e::oexps,extraArg);
  end match;
end traverseDAEExpListStmt;

protected function traverseDAEVarAttr "
Author: BZ, 2008-12
Help function to traverseDAE
"
  input Option<DAE.VariableAttributes> attr;
  input FuncExpType func;
  input Type_a iextraArg;
  output Option<DAE.VariableAttributes> traversedDaeList;
  output Type_a oextraArg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input Type_a inTypeA;
    output DAE.Exp outExp;
    output Type_a outA;
  end FuncExpType;
  replaceable type Type_a subtypeof Any;
algorithm
  (traversedDaeList,oextraArg) := match(attr, iextraArg)
    local
      Option<DAE.Exp> quantity,unit,displayUnit,min,max,start,fixed,nominal,eb;
      Option<DAE.StartOrigin> so;
      Option<DAE.StateSelect> stateSelect;
      Option<DAE.Uncertainty> uncertainty;
      Option<DAE.Distribution> distribution;
      Option<Boolean> ip,fn;
      Type_a extraArg;

    case(SOME(DAE.VAR_ATTR_REAL(quantity,unit,displayUnit,min,max,start,fixed,nominal,stateSelect,uncertainty,distribution,eb,ip,fn,so)), extraArg)
      algorithm
        (quantity,extraArg) := traverseDAEOptExp(quantity,func,extraArg);
        (unit,extraArg) := traverseDAEOptExp(unit,func,extraArg);
        (displayUnit,extraArg) := traverseDAEOptExp(displayUnit,func,extraArg);
        (min,extraArg) := traverseDAEOptExp(min,func,extraArg);
        (max,extraArg) := traverseDAEOptExp(max,func,extraArg);
        (start,extraArg) := traverseDAEOptExp(start,func,extraArg);
        (fixed,extraArg) := traverseDAEOptExp(fixed,func,extraArg);
        (nominal,extraArg) := traverseDAEOptExp(nominal,func,extraArg);
      then (SOME(DAE.VAR_ATTR_REAL(quantity,unit,displayUnit,min,max,start,fixed,nominal,stateSelect,uncertainty,distribution,eb,ip,fn,so)),extraArg);

    case(SOME(DAE.VAR_ATTR_INT(quantity,min,max,start,fixed,uncertainty,distribution,eb,ip,fn,so)), extraArg)
      algorithm
        (quantity,extraArg) := traverseDAEOptExp(quantity,func,extraArg);
        (min,extraArg) := traverseDAEOptExp(min,func,extraArg);
        (max,extraArg) := traverseDAEOptExp(max,func,extraArg);
        (start,extraArg) := traverseDAEOptExp(start,func,extraArg);
        (fixed,extraArg) := traverseDAEOptExp(fixed,func,extraArg);
      then (SOME(DAE.VAR_ATTR_INT(quantity,min,max,start,fixed,uncertainty,distribution,eb,ip,fn,so)),extraArg);

      case(SOME(DAE.VAR_ATTR_BOOL(quantity,start,fixed,eb,ip,fn,so)), extraArg)
        algorithm
          (quantity,extraArg) := traverseDAEOptExp(quantity,func,extraArg);
          (start,extraArg) := traverseDAEOptExp(start,func,extraArg);
          (fixed,extraArg) := traverseDAEOptExp(fixed,func,extraArg);
        then (SOME(DAE.VAR_ATTR_BOOL(quantity,start,fixed,eb,ip,fn,so)),extraArg);
      // BTH
      case(SOME(DAE.VAR_ATTR_CLOCK(_,_)), extraArg)
        then (attr,extraArg);

      case(SOME(DAE.VAR_ATTR_STRING(quantity,start,fixed,eb,ip,fn,so)), extraArg)
        algorithm
          (quantity,extraArg) := traverseDAEOptExp(quantity,func,extraArg);
          (start,extraArg) := traverseDAEOptExp(start,func,extraArg);
          (fixed,extraArg) := traverseDAEOptExp(fixed,func,extraArg);
        then (SOME(DAE.VAR_ATTR_STRING(quantity,start,fixed,eb,ip,fn,so)),extraArg);

      case(SOME(DAE.VAR_ATTR_ENUMERATION(quantity,min,max,start,fixed,eb,ip,fn,so)), extraArg)
        algorithm
          (quantity,extraArg) := traverseDAEOptExp(quantity,func,extraArg);
          (start,extraArg) := traverseDAEOptExp(start,func,extraArg);
        then (SOME(DAE.VAR_ATTR_ENUMERATION(quantity,min,max,start,fixed,eb,ip,fn,so)),extraArg);

      case (NONE(), extraArg) then (NONE(),extraArg);

  end match;
end traverseDAEVarAttr;

public function isExtFunction "returns true if element matches an external function"
  input DAE.Function elt;
  output Boolean res;
algorithm
  res := match elt
    case DAE.FUNCTION(functions=DAE.FUNCTION_EXT()::_) then true;
    else false;
  end match;
end isExtFunction;


public function functionName "returns the name of a FUNCTION or RECORD_CONSTRUCTOR"
  input DAE.Function elt;
  output Absyn.Path name;
algorithm
  name:= match elt
    case DAE.FUNCTION(path=name) then name;
    case DAE.RECORD_CONSTRUCTOR(path=name) then name;
  end match;
end functionName;

public function inlineTypeEqual
  input DAE.InlineType it1;
  input DAE.InlineType it2;
  output Boolean b;
algorithm
  b := match (it1, it2)
    case (DAE.NORM_INLINE(), DAE.NORM_INLINE()) then true;
    case (DAE.BUILTIN_EARLY_INLINE(), DAE.BUILTIN_EARLY_INLINE()) then true;
    case (DAE.EARLY_INLINE(), DAE.EARLY_INLINE()) then true;
    case (DAE.DEFAULT_INLINE(), DAE.DEFAULT_INLINE()) then true;
    case (DAE.NO_INLINE(), DAE.NO_INLINE()) then true;
    case (DAE.AFTER_INDEX_RED_INLINE(), DAE.AFTER_INDEX_RED_INLINE()) then true;
    else false;
  end match;
end inlineTypeEqual;

public function daeElements "Retrieve the elements from a DAEList"
  input DAE.DAElist dae;
  output list<DAE.Element> elts;
algorithm
  elts := match dae
    case DAE.DAE(elts) then elts;
  end match;
end daeElements;

public function splitElements
  "This functions splits DAE elements into multiple groups."
  input list<DAE.Element> elements;
  output list<DAE.Element> variables = {};
  output list<DAE.Element> initialEquations = {};
  output list<DAE.Element> initialAlgorithms = {};
  output list<DAE.Element> equations = {};
  output list<DAE.Element> algorithms = {};
  output list<DAE.Element> classAttributes = {};
  output list<DAE.Element> constraints = {};
  output list<DAE.Element> externalObjects = {};
  output list<DAEDumpTypes.compWithSplitElements> stateMachineComps = {};
  output list<SCode.Comment> comments = {};
protected
  DAEDumpTypes.compWithSplitElements split_comp;
algorithm
  for e in elements loop
    () := match e
      case DAE.VAR()
        algorithm variables := e :: variables; then ();

      case DAE.INITIALEQUATION()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_ARRAY_EQUATION()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_COMPLEX_EQUATION()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIALDEFINE()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_IF_EQUATION()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_FOR_EQUATION()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_ASSERT()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_TERMINATE()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIAL_NORETCALL()
        algorithm initialEquations := e :: initialEquations; then ();
      case DAE.INITIALALGORITHM()
        algorithm initialAlgorithms := e :: initialAlgorithms; then ();

      case DAE.EQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.EQUEQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.ARRAY_EQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.COMPLEX_EQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.DEFINE()
        algorithm equations := e :: equations; then ();
      case DAE.ASSERT()
        algorithm equations := e :: equations; then ();
      case DAE.TERMINATE()
        algorithm equations := e :: equations; then ();
      case DAE.IF_EQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.FOR_EQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.WHEN_EQUATION()
        algorithm equations := e :: equations; then ();
      case DAE.REINIT()
        algorithm equations := e :: equations; then ();
      case DAE.NORETCALL()
        algorithm equations := e :: equations; then ();

      case DAE.ALGORITHM()
        algorithm algorithms := e :: algorithms; then ();
      case DAE.CONSTRAINT()
        algorithm constraints := e :: constraints; then ();
      case DAE.CLASS_ATTRIBUTES()
        algorithm classAttributes := e :: classAttributes; then ();
      case DAE.EXTOBJECTCLASS()
        algorithm externalObjects := e :: externalObjects; then ();
      case DAE.COMP()
        algorithm variables := listAppend(e.dAElist, variables); then ();
      case DAE.FLAT_SM()
        algorithm
          split_comp := splitComponent(DAE.COMP(e.ident, e.dAElist,
            DAE.emptyElementSource, SOME(SCode.COMMENT(NONE(), SOME("stateMachine")))));
          stateMachineComps := split_comp :: stateMachineComps;
        then
          ();
      case DAE.SM_COMP()
        algorithm
          split_comp := splitComponent(DAE.COMP(ComponentReference.crefStr(e.componentRef),
            e.dAElist, DAE.emptyElementSource, SOME(SCode.COMMENT(NONE(), SOME("state")))));
          stateMachineComps := split_comp :: stateMachineComps;
        then
          ();

      case DAE.COMMENT()
        algorithm comments := e.cmt :: comments; then ();

      else
        algorithm
          Error.addInternalError("DAEUtil.splitElements got unknown element.", Absyn.dummyInfo);
        then
          fail();
    end match;
  end for;

  variables := listReverse(variables);
  initialEquations := listReverse(initialEquations);
  initialAlgorithms := listReverse(initialAlgorithms);
  equations := listReverse(equations);
  algorithms := listReverse(algorithms);
  classAttributes := listReverse(classAttributes);
  constraints := listReverse(constraints);
  externalObjects := listReverse(externalObjects);
  stateMachineComps := listReverse(stateMachineComps);
end splitElements;

public function splitComponent
  "Transforms a DAE.COMP to a DAEDump.COMP_WITH_SPLIT."
  input DAE.Element component;
  output DAEDumpTypes.compWithSplitElements splitComponent;
protected
  list<DAE.Element> v, ie, ia, e, a, co, o, ca;
  list<DAEDumpTypes.compWithSplitElements> sm;
protected
  DAEDumpTypes.splitElements split_el;
algorithm
  splitComponent := match component
    case DAE.COMP()
      algorithm
        (v, ie, ia, e, a, co, o, ca, sm) := splitElements(component.dAElist);
        split_el := DAEDumpTypes.SPLIT_ELEMENTS(v, ie, ia, e, a, co, o, ca, sm);
      then
        DAEDumpTypes.COMP_WITH_SPLIT(component.ident, split_el, component.comment);
  end match;
end splitComponent;

protected function isIfEquation "Succeeds if Element is an if-equation.
"
  input DAE.Element inElement;
algorithm
  ():=
  match inElement
    case DAE.IF_EQUATION() then ();
    case DAE.INITIAL_IF_EQUATION() then ();
  end match;
end isIfEquation;

// protected function transformDerInline "This is not used.
//   Simple euler inline of the equation system; only does explicit euler, and only der(cref)"
//   input DAE.DAElist dae;
//   output DAE.DAElist d;
// algorithm
//   d := matchcontinue (dae)
//     local
//       HashTable.HashTable ht;
//     case _
//       equation
//         false = Flags.isSet(Flags.FRONTEND_INLINE_EULER);
//       then dae;
//     case _
//       equation
//         ht = HashTable.emptyHashTable();
//         (d,_,ht) = traverseDAE(dae,AvlTreePathFunction.Tree.EMPTY(),simpleInlineDerEuler,ht);
//       then d;
//   end matchcontinue;
// end transformDerInline;
//
// protected function simpleInlineDerEuler "This is not used.
//   Helper function of transformDerInline."
//   input tuple<DAE.Exp,HashTable.HashTable> itpl;
//   output tuple<DAE.Exp,HashTable.HashTable> otpl;
// algorithm
//   otpl := matchcontinue (itpl)
//     local
//       DAE.ComponentRef cr,cref_1,cref_2;
//       HashTable.HashTable crs0,crs1;
//       DAE.Exp exp,e1,e2;
//
//     case ((DAE.CALL(path=Absyn.IDENT("der"),expLst={exp as DAE.CREF(componentRef = cr, ty = DAE.T_REAL(varLst = _))}),crs0))
//       equation
//         cref_1 = ComponentReferenceBasics.makeCrefQual("$old",DAE.T_REAL_DEFAULT,{},cr);
//         cref_2 = ComponentReferenceBasics.makeCrefIdent("$current_step_size",DAE.T_REAL_DEFAULT,{});
//         e1 = Expression.makeCrefExp(cref_1,DAE.T_REAL_DEFAULT);
//         e2 = Expression.makeCrefExp(cref_2,DAE.T_REAL_DEFAULT);
//         exp = DAE.BINARY(
//                 DAE.BINARY(exp, DAE.SUB(DAE.T_REAL_DEFAULT), e1),
//                 DAE.DIV(DAE.T_REAL_DEFAULT),
//                 e2);
//         crs1 = BaseHashTable.add((cr,0),crs0);
//       then
//         ((exp,crs1));
//
//     case ((exp,crs0)) then ((exp,crs0));
//
//   end matchcontinue;
// end simpleInlineDerEuler;

public function transformationsBeforeBackend
  input AvlTreePathFunction.Tree functions;
  input DAE.DAElist inDAElist;
  input StateMachineToDataFlowFunc stateMachineToDataFlow;
  output DAE.DAElist outDAElist;
  partial function StateMachineToDataFlowFunc
    input AvlTreePathFunction.Tree functions;
    input DAE.DAElist inDAElist;
    output DAE.DAElist outDAElist;
  end StateMachineToDataFlowFunc;
protected
  DAE.DAElist dAElist;
  list<DAE.Element> elts;
algorithm
  // Transform Modelica state machines to flat data-flow equations
  dAElist := stateMachineToDataFlow(functions, inDAElist);

  // This is stupid, but `outDAElist := dAElist` causes crashes for some reason. GC bug?
  DAE.DAE(elts) := dAElist;
  outDAElist := DAE.DAE(elts);

  // Don't even run the function to try and do this; it doesn't work very well
  // outDAElist := transformDerInline(outDAElist);
end transformationsBeforeBackend;

public function addFunctionDefinition
"adds a functionDefinition to a function. can be used to add function_der_mapper to a function"
  input DAE.Function ifunc;
  input DAE.FunctionDefinition iFuncDef;
  output DAE.Function func = ifunc;
algorithm
  () := match func
    case DAE.FUNCTION()
      algorithm
        func.functions := List.appendElt(iFuncDef, func.functions);
      then
        ();

    else ();
  end match;
end addFunctionDefinition;

public function getInfo
  input tuple<AvlTreePathFunction.Key,AvlTreePathFunction.Value> tpl;
  output String str;
algorithm
  str := match tpl
    local
      Absyn.Path p;
    case (p, NONE())
      algorithm
        str := AbsynUtil.pathString(p) + " [invalid]";
      then
        str;
    case (p, SOME(_))
      algorithm
        str := AbsynUtil.pathString(p) + " [valid]  ";
      then
        str;
  end match;
end getInfo;

public function varName
  input DAE.Element var;
  output String name;
algorithm
  DAE.VAR(componentRef=DAE.CREF_IDENT(ident=name)) := var;
end varName;

public function typeVarIdent
  input DAE.Var var;
  output DAE.Ident name;
algorithm
  DAE.TYPES_VAR(name=name) := var;
end typeVarIdent;

public function typeVarIdentEqual
  input DAE.Var var;
  input String name;
  output Boolean b;
protected
  String name2;
algorithm
  DAE.TYPES_VAR(name=name2) := var;
  b := stringEq(name,name2);
end typeVarIdentEqual;

public function varType
  input DAE.Var var;
  output DAE.Type type_;
algorithm
  DAE.TYPES_VAR(ty=type_) := var;
end varType;

public function bindingExp "
  help function to instBinding, returns the expression of a binding"
  input DAE.Binding bind;
  output Option<DAE.Exp> exp;
algorithm
  exp := match bind
  local DAE.Exp e; Values.Value v;
    case DAE.UNBOUND() then NONE();
    case DAE.EQBOUND(evaluatedExp = SOME(v))
      algorithm
        e := ValuesUtil.valueExp(v);
      then
        SOME(e);
    case DAE.EQBOUND(exp = e) then SOME(e);
    case DAE.VALBOUND(valBound=v)
      algorithm
        e := ValuesUtil.valueExp(v);
      then
        SOME(e);
  end match;
end bindingExp;

public function isBound
  input DAE.Binding inBinding;
  output Boolean outIsBound;
algorithm
  outIsBound := match inBinding
    case DAE.UNBOUND() then false;
    else true;
  end match;
end isBound;

public function getElements
  input DAE.DAElist inDAE;
  output list<DAE.Element> outElements;
algorithm
  DAE.DAE(outElements) := inDAE;
end getElements;

public function daeDescription
  input DAE.DAElist inDAE;
  output String comment;
algorithm
  comment := match inDAE
    case DAE.DAE(elementLst=DAE.COMP(comment=SOME(SCode.COMMENT(comment=SOME(comment))))::_) then comment;
    else "";
  end match;
end daeDescription;

public function replaceCallAttrType  "replaces the type in the geiven DAE.CALL_ATTR"
  input DAE.CallAttributes caIn;
  input DAE.Type typeIn;
  output DAE.CallAttributes caOut;
algorithm
  caOut := caIn;
  caOut.ty := typeIn;
  if Types.isTuple(typeIn) then
    caOut.tuple_ := true;
  end if;
end replaceCallAttrType;

public function funcIsRecord
  input DAE.Function func;
  output Boolean isRec;
algorithm
  isRec := match func
    case DAE.RECORD_CONSTRUCTOR()
      then true;
    else
      then false;
   end match;
end funcIsRecord;

public function toDAEInnerOuter
  input Absyn.InnerOuter ioIn;
  output DAE.VarInnerOuter ioOut;
algorithm
  ioOut := match ioIn
    case Absyn.INNER() then DAE.INNER();
    case Absyn.OUTER() then DAE.OUTER();
    case Absyn.INNER_OUTER() then DAE.INNER_OUTER();
    case Absyn.NOT_INNER_OUTER() then DAE.NOT_INNER_OUTER();
  end match;
end toDAEInnerOuter;

public function getAssertConditionCrefs"gets the crefs of the assert condition.
author:Waurich 2015-04"
  input DAE.Statement stmt;
  input list<DAE.ComponentRef> crefsIn;
  output list<DAE.ComponentRef> crefsOut;
algorithm
  crefsOut := match stmt
    local
      DAE.Exp cond;
      list<DAE.ComponentRef> crefs;
  case DAE.STMT_ASSERT(cond=cond)
    algorithm
      crefs := Expression.extractCrefsFromExp(cond);
    then (listAppend(crefsIn,crefs));
    else
    then crefsIn;
  end match;
end getAssertConditionCrefs;

public function getSubscriptIndex "author: marcusw
  Get the index of the given subscript as Integer. If the subscript is not a constant integer, the function returns -1."
  input DAE.Subscript iSubscript;
  output Integer oIndex;
protected
  Integer index;
algorithm
  oIndex := match iSubscript
    case DAE.INDEX(DAE.ICONST(integer=index))
      then index;
    case DAE.INDEX(DAE.ENUM_LITERAL(index=index))
      then index;
    else
      then -1;
  end match;
end getSubscriptIndex;

public

protected

public function getVarBinding "
  Retrive the binding from a list of Elements
  that matches the given cref
"
  input list<DAE.Element> iels;
  input DAE.ComponentRef icr;
  output Option<DAE.Exp> obnd;
protected
  DAE.ComponentRef cr;
  DAE.Exp e;
algorithm
  obnd := NONE();
  for i in iels loop
    obnd := match i
      case DAE.VAR(componentRef = cr, binding = obnd)
        algorithm
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      case DAE.DEFINE(componentRef = cr, exp = e)
        algorithm
          obnd := SOME(e);
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      case DAE.INITIALDEFINE(componentRef = cr, exp = e)
        algorithm
          obnd := SOME(e);
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      case DAE.EQUATION(exp = DAE.CREF(componentRef = cr), scalar = e)
        algorithm
          obnd := SOME(e);
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      case DAE.EQUATION(exp = e, scalar = DAE.CREF(componentRef = cr))
        algorithm
          obnd := SOME(e);
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      case DAE.INITIALEQUATION(exp1 = DAE.CREF(componentRef = cr), exp2 = e)
        algorithm
          obnd := SOME(e);
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      case DAE.INITIALEQUATION(exp1 = e, exp2 = DAE.CREF(componentRef = cr))
        algorithm
          obnd := SOME(e);
          if ComponentReferenceBasics.crefEqualNoStringCompare(icr, cr) then
            return;
          end if;
        then
          obnd;

      else obnd;

    end match;
  end for;
end getVarBinding;

public function evaluateCref
"pour man's constant evaluation"
  input DAE.ComponentRef icr;
  input list<DAE.Element> iels;
  output Option<DAE.Exp> oexp;
protected
  DAE.Exp e, ee;
  list<DAE.ComponentRef> crefs;
  list<Option<DAE.Exp>> oexps;
algorithm
  oexp := getVarBinding(iels, icr);
  if isSome(oexp) then
    SOME(e) := oexp;
    (e, _) := ExpressionSimplify.simplify(e);
    // is constant
    if Expression.isConst(e) then
      oexp := SOME(e);
      return;
    end if;
    // not constant
    crefs := Expression.getAllCrefs(e);
    oexps := List.map1(crefs, evaluateCref, iels);
    for c in crefs loop
      SOME(ee)::oexps := oexps;
      e := Expression.replaceCref(e, (c, ee));
      (e, _) := ExpressionSimplify.simplify(e);
    end for;
    oexp := SOME(e);
  end if;
end evaluateCref;

public function evaluateExp
"pour man's constant evaluation"
  input DAE.Exp iexp;
  input list<DAE.Element> iels;
  output Option<DAE.Exp> oexp = NONE();
protected
  DAE.Exp e, ee;
  list<DAE.ComponentRef> crefs;
  list<Option<DAE.Exp>> oexps;
algorithm
  // is constant
  if Expression.isConst(iexp) then
    oexp := SOME(iexp);
    return;
  end if;

  // not constant
  try
    e := iexp;
    crefs := Expression.getAllCrefs(e);
    oexps := List.map1(crefs, evaluateCref, iels);
    for c in crefs loop
      SOME(ee)::oexps := oexps;
      e := Expression.replaceCrefBottomUp(e, c, ee);
      (e, _) := ExpressionSimplify.simplify(e);
    end for;
    oexp := SOME(e);
  else
    oexp := NONE();
  end try;
end evaluateExp;

public function replaceCrefBottomUp
  input DAE.Exp inExp;
  input VarTransform.VariableReplacements replIn;
  output DAE.Exp outExp;
  output VarTransform.VariableReplacements replOut;
algorithm
  replOut := replIn;
  (outExp,_) := Expression.traverseExpBottomUp(inExp,replaceCompRef,replIn);
end replaceCrefBottomUp;

protected function replaceCompRef
  input DAE.Exp inExp;
  input VarTransform.VariableReplacements replIn;
  output DAE.Exp outExp;
  output VarTransform.VariableReplacements replOut;
algorithm
  replOut := replIn;
  (outExp,_) := VarTransform.replaceExp(inExp,replIn,NONE());
end replaceCompRef;

public function connectorTypeStr
  input DAE.ConnectorType connectorType;
  output String string;
algorithm
  string := match connectorType
    local
      DAE.ComponentRef cref;
      String cref_str;

    case DAE.POTENTIAL() then "";
    case DAE.FLOW() then "flow";
    case DAE.STREAM(NONE()) then "stream()";
    case DAE.STREAM(SOME(cref))
      algorithm
        cref_str := ComponentReferenceBasics.printComponentRefStr(cref);
      then
        "stream(" + cref_str + ")";
    else "non connector";
  end match;
end connectorTypeStr;

public function getParameters
  input list<DAE.Element> elts;
  input list<DAE.Element> acc;
  output list<DAE.Element> params;
algorithm
  params := match elts
    local
      DAE.Element e;
      list<DAE.Element> rest, celts, a;

    case {} then acc;

    case (DAE.COMP(dAElist = celts))::rest
      algorithm
        a := getParameters(celts, acc);
        a := getParameters(rest, a);
      then
        a;

    case (e as DAE.VAR())::rest
      then if isParameterOrConstant(e)
           then e::getParameters(rest, acc)
           else getParameters(rest, acc);

    case _::rest
      then getParameters(rest, acc);

  end match;
end getParameters;

public function getInteger
  input DAE.Exp exp;
  output Integer i;
algorithm
  i := match exp
    case DAE.ICONST(integer = i) then i;
    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because expression is not an ICONST: " + ExpressionBasics.printExpStr(exp) + ".\n"});
    then fail();
  end match;
end getInteger;

annotation(__OpenModelica_Interface="frontend_base");
end DAEUtil;

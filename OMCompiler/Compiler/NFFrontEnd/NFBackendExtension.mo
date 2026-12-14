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

encapsulated package NFBackendExtension
  " ==========================================================================
    kabdelhak: The following structures are used only in the backend to avoid a
    forward dependency of the frontend to the backend. All functions for these
    structures are defined in NBVariable.mo
  ========================================================================== "

protected
  // OF imports
  import Absyn;
  import AbsynUtil;
  import DAE;
  import Dump;
  import SCode;
  import SCodeUtil;

  //NF imports
  import Attributes = NFAttributes;
  import NFBinding.Binding;
  import NFBinding.Source;
  import Call = NFCall;
  import Ceval = NFCeval;
  import ComplexType = NFComplexType;
  import NFComponent.Component;
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import ExpressionIterator = NFExpressionIterator;
  import NFFunction.Function;
  import NFPrefixes.{Direction, Variability};
  import NFInstNode.InstNode;
  import Type = NFType;
  import Variable = NFVariable;

  // Util imports
  import Pointer;
  import PointerWeak;
  import UnorderedMap;
  import MetaModelica.Dangerous.listReverseInPlace;

public
  uniontype BackendInfo
    record BACKEND_INFO
      VariableKind varKind                   "Structural kind: state, algebraic...";
      VariableAttributes attributes          "values on built-in attributes";
      Annotations annotations                "values on annotations (vendor specific)";
      Option<PointerWeak<Variable>> var_pre      "Pointer (var -> pre) or (pre -> var) if existent.";
      Option<PointerWeak<Variable>> var_seed     "Pointer (var -> seed) or (seed -> var) if existent.";
      Option<PointerWeak<Variable>> var_pder_res "Pointer (var -> pder, result var in Jacobian) or (pder -> var) if existent.";
      Option<PointerWeak<Variable>> var_pder_tmp "Pointer (var -> pder, tmp var in Jacobian) or (pder -> var) if existent.";
      Option<PointerWeak<Variable>> var_start    "Pointer (var -> start) or (start -> var) if existent.";
      Option<PointerWeak<Variable>> parent       "record parent if it is part of a record.";
    end BACKEND_INFO;

    function toString
      input BackendInfo backendInfo;
      output String str;
    algorithm
      str := VariableAttributes.toString(backendInfo.attributes);
      str := VariableKind.toString(backendInfo.varKind) + (if str == "" then "" else " " + str);
    end toString;

    function map
      input output BackendInfo binfo;
      input expFunc func;
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      binfo.attributes := VariableAttributes.map(binfo.attributes, func);
    end map;

    function getVarKind
      input BackendInfo binfo;
      output VariableKind varKind = binfo.varKind;
    end getVarKind;

    function setVarKind
      input output BackendInfo binfo;
      input VariableKind varKind;
    algorithm
      binfo.varKind := varKind;
    end setVarKind;

    function setStateSelect
      input output BackendInfo info;
      input StateSelect stateSelect_val;
      input Boolean overwrite = false;
    algorithm
      info.attributes := VariableAttributes.setStateSelect(info.attributes, stateSelect_val, overwrite);
    end setStateSelect;

    function setParent
      input output BackendInfo binfo;
      input Pointer<Variable> parent;
    algorithm
      binfo.parent := SOME(PointerWeak.downgrade(parent));
    end setParent;

    function weaken
      "A partner edge owns nothing: the variable is in `VariablePointers`."
      input Option<Pointer<Variable>> strong;
      output Option<PointerWeak<Variable>> weak;
    algorithm
      weak := match strong
        local Pointer<Variable> p;
        case SOME(p) then SOME(PointerWeak.downgrade(p));
        else NONE();
      end match;
    end weaken;

    function strengthen
      "NONE() if the partner is gone, which the callers already handle."
      input Option<PointerWeak<Variable>> weak;
      output Option<Pointer<Variable>> strong;
    algorithm
      strong := matchcontinue weak
        local PointerWeak<Variable> w;
        case SOME(w) then SOME(PointerWeak.upgrade(w));
        else NONE();
      end matchcontinue;
    end strengthen;

    partial function setPartner
      input output BackendInfo binfo;
      input Option<Pointer<Variable>> var_ptr;
    end setPartner;

    function setVarPre extends setPartner;
    algorithm
      binfo.var_pre := weaken(var_ptr);
    end setVarPre;

    function setVarSeed extends setPartner;
    algorithm
      binfo.var_seed := weaken(var_ptr);
    end setVarSeed;

    function setVarPDer extends setPartner;
      input Boolean isTmp;
    algorithm
      if isTmp then
        binfo.var_pder_tmp := weaken(var_ptr);
      else
        binfo.var_pder_res := weaken(var_ptr);
      end if;
    end setVarPDer;

    function setVarStart extends setPartner;
    algorithm
      binfo.var_start := weaken(var_ptr);
    end setVarStart;

    function setAttributes
      input output BackendInfo binfo;
      input VariableAttributes attributes;
      input Annotations annotations;
    algorithm
      binfo.attributes := attributes;
      binfo.annotations := annotations;
    end setAttributes;

    function setHideResult
      input output BackendInfo binfo;
      input Boolean hideResult;
    algorithm
      binfo := match binfo
        local
          Annotations anno;
        case BACKEND_INFO(annotations = anno as ANNOTATIONS()) algorithm
          anno.hideResult := hideResult;
          binfo.annotations := anno;
        then binfo;
        else binfo;
      end match;
    end setHideResult;

    function setFixedSize
      input output BackendInfo binfo;
    algorithm
      binfo := match binfo
        local
          Annotations anno;
        case BACKEND_INFO(annotations = anno as ANNOTATIONS()) algorithm
          anno.resizable := false;
          anno.fixedSize := true;
          binfo.annotations := anno;
        then binfo;
        else binfo;
      end match;
    end setFixedSize;

    function scalarize
      input BackendInfo binfo;
      input Integer length;
      output list<BackendInfo> binfo_list;
    algorithm
      binfo_list := match binfo.varKind
        local
          list<VariableAttributes> scalar_attributes;
          Boolean uniform;
        case VariableKind.FRONTEND_DUMMY() then List.fill(binfo, length);
        else algorithm
          (scalar_attributes, uniform) := VariableAttributes.scalarize(binfo.attributes, length);
          if uniform then
            binfo.attributes := listHead(scalar_attributes);
          end if;
        then if uniform then List.fill(binfo, length) else
          list(BACKEND_INFO(binfo.varKind, attr, binfo.annotations, binfo.var_pre, binfo.var_seed, binfo.var_pder_res, binfo.var_pder_tmp, binfo.var_start, binfo.parent) for attr in scalar_attributes);
      end match;
    end scalarize;
  end BackendInfo;

  constant BackendInfo DUMMY_BACKEND_INFO = BackendInfo.BACKEND_INFO(VariableKind.FRONTEND_DUMMY(), EMPTY_VAR_ATTR_REAL, EMPTY_ANNOTATIONS, NONE(), NONE(), NONE(), NONE(), NONE(), NONE());

  uniontype VariableKind
    record TIME end TIME;
    record ALGEBRAIC end ALGEBRAIC;
    record STATE
      Integer index                         "how often this states was differentiated";
      Option<PointerWeak<Variable>> derivative  "pointer to the derivative";
      Boolean natural                       "false if it was forced by StateSelect.always or StateSelect.prefer or generated by index reduction";
    end STATE;
    record STATE_DER
      PointerWeak<Variable> state               "Original state";
      Option<Pointer<Expression>> alias     "Optional alias state expression. Result of differentiating the state if existant!";
    end STATE_DER;
    record DUMMY_DER
      PointerWeak<Variable> dummy_state         "corresponding dummy state";
    end DUMMY_DER;
    record DUMMY_STATE
      PointerWeak<Variable> dummy_der           "corresponding dummy derivative";
    end DUMMY_STATE; // ToDo: maybe dynamic state for dynamic state selection in index reduction
    record DISCRETE end DISCRETE;
    record DISCRETE_STATE end DISCRETE_STATE;
    record PREVIOUS end PREVIOUS;
    record CLOCK end CLOCK;
    record CLOCKED end CLOCKED;
    record PARAMETER
      Option<Integer> resize_value          "if the parameter is resizable, this is the computed optimal size";
    end PARAMETER;
    record CONSTANT end CONSTANT;
    record ITERATOR end ITERATOR;
    record RECORD
      list<PointerWeak<Variable>> children;
      Variability min_var;
      Variability max_var;
    end RECORD;
    record START
      PointerWeak<Variable> original            "Pointer to the corresponding original variable.";
    end START;
    record EXTOBJ
      Absyn.Path fullClassName;
    end EXTOBJ;
    record JAC_VAR end JAC_VAR;
    record JAC_TMP_VAR end JAC_TMP_VAR;
    record SEED_VAR end SEED_VAR;
    record OPT_CONSTR end OPT_CONSTR;
    record OPT_FCONSTR end OPT_FCONSTR;
    record OPT_INPUT_WITH_DER end OPT_INPUT_WITH_DER;
    record OPT_INPUT_DER end OPT_INPUT_DER;
    record OPT_TGRID end OPT_TGRID;
    record OPT_LOOP_INPUT
      ComponentRef replaceCref;
    end OPT_LOOP_INPUT;
    // ToDo maybe deprecated:
    record ALG_STATE        "algebraic state used by inline solver" end ALG_STATE;
    record RESIDUAL_VAR end RESIDUAL_VAR;
    record DAE_AUX_VAR      "auxiliary variable used for DAEmode" end DAE_AUX_VAR;
    record LOOP_ITERATION   "used in SIMCODE, iteration variables in algebraic loops" end LOOP_ITERATION;
    record LOOP_SOLVED      "used in SIMCODE, inner variables of a torn algebraic loop" end LOOP_SOLVED;
    record FRONTEND_DUMMY   "Undefined variable type. Only to be used during frontend phase." end FRONTEND_DUMMY;
    record ALGORITHM_LOCAL  "discrete variable that only one algorithm uses, not part of the system" end ALGORITHM_LOCAL;

    function toString
      input VariableKind varKind;
      output String str;
    algorithm
      str := match varKind
        case TIME()               then "[TIME]";
        case ALGEBRAIC()          then "[ALGB]";
        case STATE()              then "[STAT]";
        case STATE_DER()          then "[DER-]";
        case DUMMY_DER()          then "[DDER]";
        case DUMMY_STATE()        then "[DSTA]";
        case DISCRETE()           then "[DISC]";
        case DISCRETE_STATE()     then "[DISS]";
        case ALGORITHM_LOCAL()    then "[ALOC]";
        case PREVIOUS()           then "[PRE-]";
        case CLOCK()              then "[CLCK]";
        case CLOCKED()            then "[CLKD]";
        case PARAMETER()          then "[PRMT]";
        case CONSTANT()           then "[CNST]";
        case ITERATOR()           then "[ITER]";
        case RECORD()             then "[RECD]";
        case START()              then "[STRT]";
        case EXTOBJ()             then "[EXTO]";
        case JAC_VAR()            then "[JVAR]";
        case JAC_TMP_VAR()        then "[JTMP]";
        case SEED_VAR()           then "[SEED]";
        case OPT_CONSTR()         then "[OPT][CONS]";
        case OPT_FCONSTR()        then "[OPT][FCON]";
        case OPT_INPUT_WITH_DER() then "[OPT][INWD]";
        case OPT_INPUT_DER()      then "[OPT][INPD]";
        case OPT_TGRID()          then "[OPT][TGRD]";
        case OPT_LOOP_INPUT()     then "[OPT][LOOP]";
        case ALG_STATE()          then "[ASTA]";
        case RESIDUAL_VAR()       then "[RES-]";
        case DAE_AUX_VAR()        then "[AUX-]";
        case LOOP_ITERATION()     then "[LOOP]";
        case LOOP_SOLVED()        then "[INNR]";
        case FRONTEND_DUMMY()     then "[DMMY]";
                                  else "[FAIL] " + getInstanceName() + " failed.";
      end match;
    end toString;

    function isTimeDependent
      input VariableKind varKind;
      output Boolean b;
    algorithm
      // ToDo: check other types!
      b := match varKind
        case PARAMETER()  then false;
        case CONSTANT()   then false;
        case ITERATOR()   then false;
        case START()      then false;
        else true;
      end match;
    end isTimeDependent;

    function fromType
      "only creates record, parameter, discrete or algebraic kind"
      input Type ty;
      input Boolean makeParam;
      output VariableKind varKind;
    protected
      Variability variability;
    algorithm
      if Type.isRecord(Type.arrayElementType(ty)) then
        variability := if makeParam then NFPrefixes.Variability.PARAMETER else NFPrefixes.Variability.CONTINUOUS;
        varKind := RECORD({}, variability, variability); // ToDo: children!
      elseif makeParam then
        varKind := PARAMETER(NONE());
      elseif Type.isDiscrete(ty) then
        varKind := DISCRETE();
      else
        varKind := ALGEBRAIC();
      end if;
    end fromType;
  end VariableKind;

  uniontype VariableAttributes
    record VAR_ATTR_REAL
      Option<Binding> quantity                "quantity";
      Option<Binding> unit                    "SI Unit for actual computation value";
      Option<Binding> displayUnit             "SI Unit only for displaying";
      Option<Binding> min                     "Lower boundry";
      Option<Binding> max                     "Upper boundry";
      Option<Binding> start                   "start value";
      Option<Binding> fixed                   "fixed - true: default for parameter/constant, false - default for other variables";
      Option<Binding> nominal                 "nominal";
      Option<StateSelect> stateSelect         "Priority to be selected as a state during index reduction";
      Option<TearingSelect> tearingSelect     "Priority to be selected as an iteration variable during tearing";
      Option<Uncertainty> uncertainty         "Attributes from data reconcilliation";
      Option<Distribution> distribution       "ToDo: ???";
      Option<Binding> binding                 "A binding expression for certain types. E.G. parameters";
      Option<Boolean> isProtected             "Defined in protected scope";
      Option<Boolean> finalPrefix             "Defined as final";
    end VAR_ATTR_REAL;

    record VAR_ATTR_INT
      Option<Binding> quantity                "quantity";
      Option<Binding> min                     "Lower boundry";
      Option<Binding> max                     "Upper boundry";
      Option<Binding> start                   "start value";
      Option<Binding> fixed                   "fixed - true: default for parameter/constant, false - default for other variables";
      Option<Uncertainty> uncertainty         "Attributes from data reconcilliation";
      Option<Distribution> distribution       "ToDo: ???";
      Option<Binding> binding                 "A binding expression for certain types. E.G. parameters";
      Option<Boolean> isProtected             "Defined in protected scope";
      Option<Boolean> finalPrefix             "Defined as final";
    end VAR_ATTR_INT;

    record VAR_ATTR_BOOL
      Option<Binding> quantity                "quantity";
      Option<Binding> start                   "start value";
      Option<Binding> fixed                   "fixed - true: default for parameter/constant, false - default for other variables";
      Option<Binding> binding                 "A binding expression for certain types. E.G. parameters";
      Option<Boolean> isProtected             "Defined in protected scope";
      Option<Boolean> finalPrefix             "Defined as final";
    end VAR_ATTR_BOOL;

    record VAR_ATTR_CLOCK
      Option<Boolean> isProtected             "Defined in protected scope";
      Option<Boolean> finalPrefix             "Defined as final";
    end VAR_ATTR_CLOCK;

    record VAR_ATTR_STRING
      "kabdelhak: why does string have quantity/start/fixed?"
      Option<Binding> quantity                "quantity";
      Option<Binding> start                   "start value";
      Option<Binding> fixed                   "fixed - true: default for parameter/constant, false - default for other variables";
      Option<Binding> binding                 "A binding expression for certain types. E.G. parameters";
      Option<Boolean> isProtected             "Defined in protected scope";
      Option<Boolean> finalPrefix             "Defined as final";
    end VAR_ATTR_STRING;

    record VAR_ATTR_ENUMERATION
      Option<Binding> quantity                "quantity";
      Option<Binding> min                     "Lower boundry";
      Option<Binding> max                     "Upper boundry";
      Option<Binding> start                   "start value";
      Option<Binding> fixed                   "fixed - true: default for parameter/constant, false - default for other variables";
      Option<Binding> binding                 "A binding expression for certain types. E.G. parameters";
      Option<Boolean> isProtected             "Defined in protected scope";
      Option<Boolean> finalPrefix             "Defined as final";
    end VAR_ATTR_ENUMERATION;

    record VAR_ATTR_RECORD
      UnorderedMap<String, Integer> indexMap;
      array<VariableAttributes> childrenAttr;
    end VAR_ATTR_RECORD;

    type VarType = enumeration(ENUMERATION, CLOCK, STRING);

    function toString
      input VariableAttributes attr;
      output String str = "";
    algorithm
      str := match attr
        case VAR_ATTR_REAL()
        then attributesToString({
          ("fixed",   Util.applyOption(attr.fixed,   Binding.getTypedExp)),
          ("start",   Util.applyOption(attr.start,   Binding.getTypedExp)),
          ("min",     Util.applyOption(attr.min,     Binding.getTypedExp)),
          ("max",     Util.applyOption(attr.max,     Binding.getTypedExp)),
          ("nominal", Util.applyOption(attr.nominal, Binding.getTypedExp))
        }, attr.stateSelect, attr.tearingSelect);

        case VAR_ATTR_INT()
        then attributesToString({
          ("fixed", Util.applyOption(attr.fixed, Binding.getTypedExp)),
          ("start", Util.applyOption(attr.start, Binding.getTypedExp)),
          ("min",   Util.applyOption(attr.min,   Binding.getTypedExp)),
          ("max",   Util.applyOption(attr.max,   Binding.getTypedExp))
        }, NONE(), NONE());

        case VAR_ATTR_BOOL()
        then attributesToString({
          ("fixed", Util.applyOption(attr.fixed, Binding.getTypedExp)),
          ("start", Util.applyOption(attr.start, Binding.getTypedExp))
        }, NONE(), NONE());

        case VAR_ATTR_CLOCK()
        then "";

        case VAR_ATTR_STRING()
        then attributesToString({
          ("fixed", Util.applyOption(attr.fixed, Binding.getTypedExp)),
          ("start", Util.applyOption(attr.start, Binding.getTypedExp))
        }, NONE(), NONE());

        case VAR_ATTR_ENUMERATION()
        then attributesToString({
          ("fixed", Util.applyOption(attr.fixed, Binding.getTypedExp)),
          ("start", Util.applyOption(attr.start, Binding.getTypedExp)),
          ("min",   Util.applyOption(attr.min,   Binding.getTypedExp)),
          ("max",   Util.applyOption(attr.max,   Binding.getTypedExp))
        }, NONE(), NONE());

        case VAR_ATTR_RECORD()
        then List.toString(UnorderedMap.toList(attr.indexMap), function recordString(childrenAttr = attr.childrenAttr), List.Style.FLAT);

        else getInstanceName() + " failed. Attribute string could not be created.";
      end match;
      // put the string in parentheses only if it is not empty
      str := if "" == str then "" else "(" + str + ")";
    end toString;

    function recordString
      input tuple<String, Integer> attr_tpl;
      input array<VariableAttributes> childrenAttr;
      output String str;
    protected
      String name;
      Integer index;
    algorithm
      (name, index) := attr_tpl;
      str := name + toString(childrenAttr[index]);
    end recordString;

    function create
      input list<tuple<String, Binding>> attrs;
      input Type ty;
      input Attributes compAttrs;
      input list<Variable> children;
      input SCode.Comment comment;
      output VariableAttributes attributes;
    protected
      Boolean is_final;
      ComplexType complexTy;
    algorithm
      is_final := compAttrs.isFinal or
                  compAttrs.variability == Variability.STRUCTURAL_PARAMETER;

      attributes := match Type.arrayElementType(ty)
        case Type.REAL()        then createReal(attrs, is_final, comment);
        case Type.INTEGER()     then createInt(attrs, is_final);
        case Type.BOOLEAN()     then createBool(attrs, is_final);
        case Type.STRING()      then createString(attrs, is_final);
        case Type.ENUMERATION() then createEnum(attrs, is_final);
        case Type.CLOCK()       then createClock(is_final);
        case Type.COMPLEX(complexTy = complexTy as ComplexType.RECORD())
        then createRecord(attrs, complexTy.indexMap, children, is_final);

        else createReal(attrs, is_final, comment);
      end match;
    end create;

    function map
      input output VariableAttributes attributes;
      input expFunc func;
      input Boolean shallow = false "only the attribute expressions themselves, not their subexpressions";
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      attributes := match attributes
        case VAR_ATTR_REAL() algorithm
          attributes.quantity     := Util.applyOption(attributes.quantity,    function mapBinding(func = func, shallow = shallow));
          attributes.unit         := Util.applyOption(attributes.unit,        function mapBinding(func = func, shallow = shallow));
          attributes.displayUnit  := Util.applyOption(attributes.displayUnit, function mapBinding(func = func, shallow = shallow));
          attributes.min          := Util.applyOption(attributes.min,         function mapBinding(func = func, shallow = shallow));
          attributes.max          := Util.applyOption(attributes.max,         function mapBinding(func = func, shallow = shallow));
          attributes.start        := Util.applyOption(attributes.start,       function mapBinding(func = func, shallow = shallow));
          attributes.fixed        := Util.applyOption(attributes.fixed,       function mapBinding(func = func, shallow = shallow));
          attributes.nominal      := Util.applyOption(attributes.nominal,     function mapBinding(func = func, shallow = shallow));
          attributes.binding      := Util.applyOption(attributes.binding,     function mapBinding(func = func, shallow = shallow));
        then attributes;

        case VAR_ATTR_INT() algorithm
          attributes.quantity     := Util.applyOption(attributes.quantity,    function mapBinding(func = func, shallow = shallow));
          attributes.min          := Util.applyOption(attributes.min,         function mapBinding(func = func, shallow = shallow));
          attributes.max          := Util.applyOption(attributes.max,         function mapBinding(func = func, shallow = shallow));
          attributes.start        := Util.applyOption(attributes.start,       function mapBinding(func = func, shallow = shallow));
          attributes.fixed        := Util.applyOption(attributes.fixed,       function mapBinding(func = func, shallow = shallow));
          attributes.binding      := Util.applyOption(attributes.binding,     function mapBinding(func = func, shallow = shallow));
        then attributes;

        case VAR_ATTR_BOOL() algorithm
          attributes.quantity     := Util.applyOption(attributes.quantity,    function mapBinding(func = func, shallow = shallow));
          attributes.start        := Util.applyOption(attributes.start,       function mapBinding(func = func, shallow = shallow));
          attributes.fixed        := Util.applyOption(attributes.fixed,       function mapBinding(func = func, shallow = shallow));
          attributes.binding      := Util.applyOption(attributes.binding,     function mapBinding(func = func, shallow = shallow));
        then attributes;

        case VAR_ATTR_STRING() algorithm
          attributes.quantity     := Util.applyOption(attributes.quantity,    function mapBinding(func = func, shallow = shallow));
          attributes.start        := Util.applyOption(attributes.start,       function mapBinding(func = func, shallow = shallow));
          attributes.fixed        := Util.applyOption(attributes.fixed,       function mapBinding(func = func, shallow = shallow));
          attributes.binding      := Util.applyOption(attributes.binding,     function mapBinding(func = func, shallow = shallow));
        then attributes;

        case VAR_ATTR_ENUMERATION() algorithm
          attributes.quantity     := Util.applyOption(attributes.quantity,    function mapBinding(func = func, shallow = shallow));
          attributes.min          := Util.applyOption(attributes.min,         function mapBinding(func = func, shallow = shallow));
          attributes.max          := Util.applyOption(attributes.max,         function mapBinding(func = func, shallow = shallow));
          attributes.start        := Util.applyOption(attributes.start,       function mapBinding(func = func, shallow = shallow));
          attributes.fixed        := Util.applyOption(attributes.fixed,       function mapBinding(func = func, shallow = shallow));
          attributes.binding      := Util.applyOption(attributes.binding,     function mapBinding(func = func, shallow = shallow));
        then attributes;

        case VAR_ATTR_RECORD() algorithm
          attributes.childrenAttr := listArray(list(map(attr, func, shallow) for attr in attributes.childrenAttr));
        then attributes;

        else attributes;
      end match;
    end map;

    function mapBinding
      input output Binding binding;
      input expFunc func;
      input Boolean shallow;
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      binding := if shallow then Binding.mapExpShallow(binding, func) else Binding.mapExp(binding, func);
    end mapBinding;

    function setFixed
      input output VariableAttributes attributes;
      input Type ty;
      input Boolean b = true;
      input Boolean overwrite = false;
    protected
      list<Integer> sizes;
      Expression start, iter_range, fixedExp = Expression.BOOLEAN(b);
      Option<Expression> step;
      InstNode iter_name;
      list<tuple<InstNode, Expression>> iterators = {};
      Binding fixedBinding;
    algorithm
      // make array constructor if it is an array
      if Type.isArray(ty) then
        sizes := list(Dimension.size(dim) for dim in Type.arrayDims(ty));
        start         := Expression.INTEGER(1);
        step          := NONE();
        for stop in sizes loop
          iter_name   := InstNode.newUniqueIterator();
          iter_range  := Expression.RANGE(Type.INTEGER(), start, step, Expression.INTEGER(stop));
          iterators   := (iter_name, iter_range) :: iterators;
        end for;
        fixedExp := Expression.CALL(Call.TYPED_ARRAY_CONSTRUCTOR(ty, Expression.variability(fixedExp), NFPrefixes.Purity.PURE, fixedExp, listReverse(iterators)));
      end if;
      fixedBinding := Binding.makeFlat(fixedExp, Variability.CONSTANT, Source.GENERATED, Absyn.dummyInfo);

      attributes := match attributes
        case VAR_ATTR_REAL() guard(overwrite or isNone(attributes.fixed)) algorithm
          attributes.fixed := SOME(fixedBinding);
        then attributes;

        case VAR_ATTR_INT() guard(overwrite or isNone(attributes.fixed)) algorithm
          attributes.fixed := SOME(fixedBinding);
        then attributes;

        case VAR_ATTR_BOOL() guard(overwrite or isNone(attributes.fixed)) algorithm
          attributes.fixed := SOME(fixedBinding);
        then attributes;

        case VAR_ATTR_STRING() guard(overwrite or isNone(attributes.fixed)) algorithm
          attributes.fixed := SOME(fixedBinding);
        then attributes;

        case VAR_ATTR_ENUMERATION() guard(overwrite or isNone(attributes.fixed)) algorithm
          attributes.fixed := SOME(fixedBinding);
        then attributes;

        else attributes;
      end match;
    end setFixed;

    function isFixed
      input VariableAttributes attributes;
      output Boolean fixed;
    algorithm
      fixed := match attributes
        local
          Binding b;
        case VAR_ATTR_REAL(fixed = SOME(b))        then Expression.isAllTrue(Binding.getTypedExp(b));
        case VAR_ATTR_INT(fixed = SOME(b))         then Expression.isAllTrue(Binding.getTypedExp(b));
        case VAR_ATTR_BOOL(fixed = SOME(b))        then Expression.isAllTrue(Binding.getTypedExp(b));
        case VAR_ATTR_STRING(fixed = SOME(b))      then Expression.isAllTrue(Binding.getTypedExp(b));
        case VAR_ATTR_ENUMERATION(fixed = SOME(b)) then Expression.isAllTrue(Binding.getTypedExp(b));
                                                   else false;
      end match;
    end isFixed;

    function setStartAttribute
      input output VariableAttributes attributes;
      input Expression start;
      input Boolean overwrite = false;
    protected
      Binding startBinding;
    algorithm
      startBinding := Binding.makeFlat(start, Expression.variability(start), Source.GENERATED, Absyn.dummyInfo);
      attributes := match attributes
        case VAR_ATTR_REAL() guard(overwrite or isNone(attributes.start)) algorithm
          attributes.start := SOME(startBinding);
        then attributes;

        case VAR_ATTR_INT() guard(overwrite or isNone(attributes.start)) algorithm
          attributes.start := SOME(startBinding);
        then attributes;

        case VAR_ATTR_BOOL() guard(overwrite or isNone(attributes.start)) algorithm
          attributes.start := SOME(startBinding);
        then attributes;

        case VAR_ATTR_STRING() guard(overwrite or isNone(attributes.start)) algorithm
          attributes.start := SOME(startBinding);
        then attributes;

        case VAR_ATTR_ENUMERATION() guard(overwrite or isNone(attributes.start)) algorithm
          attributes.start := SOME(startBinding);
        then attributes;

        else attributes;
      end match;
    end setStartAttribute;

    function getStartAttribute
      input VariableAttributes attributes;
      output Option<Expression> start;
    algorithm
      start := match attributes
        case VAR_ATTR_REAL()          then Util.applyOption(attributes.start, Binding.getTypedExp);
        case VAR_ATTR_INT()           then Util.applyOption(attributes.start, Binding.getTypedExp);
        case VAR_ATTR_BOOL()          then Util.applyOption(attributes.start, Binding.getTypedExp);
        case VAR_ATTR_STRING()        then Util.applyOption(attributes.start, Binding.getTypedExp);
        case VAR_ATTR_ENUMERATION()   then Util.applyOption(attributes.start, Binding.getTypedExp);
        else NONE();
      end match;
    end getStartAttribute;

    function getFixedAttribute
      input VariableAttributes attributes;
      output Option<Expression> fixed;
    algorithm
      fixed := match attributes
        case VAR_ATTR_REAL()          then Util.applyOption(attributes.fixed, Binding.getTypedExp);
        case VAR_ATTR_INT()           then Util.applyOption(attributes.fixed, Binding.getTypedExp);
        case VAR_ATTR_BOOL()          then Util.applyOption(attributes.fixed, Binding.getTypedExp);
        case VAR_ATTR_STRING()        then Util.applyOption(attributes.fixed, Binding.getTypedExp);
        case VAR_ATTR_ENUMERATION()   then Util.applyOption(attributes.fixed, Binding.getTypedExp);
        else NONE();
      end match;
    end getFixedAttribute;

    function removeStart
      input output VariableAttributes attributes;
    algorithm
      attributes := match attributes
        case VAR_ATTR_REAL() algorithm attributes.start := NONE(); then attributes;
        case VAR_ATTR_INT() algorithm attributes.start := NONE(); then attributes;
        case VAR_ATTR_BOOL() algorithm attributes.start := NONE(); then attributes;
        case VAR_ATTR_STRING() algorithm attributes.start := NONE(); then attributes;
        case VAR_ATTR_ENUMERATION() algorithm attributes.start := NONE(); then attributes;
        else attributes;
      end match;
    end removeStart;

    function setMin
      input output VariableAttributes attributes;
      input Option<Expression> min_val;
      input Boolean overwrite = false;
    protected
      Option<Binding> min_binding = Util.applyOption(min_val, expToGeneratedBinding);
    algorithm
      attributes := match attributes

        case VAR_ATTR_REAL() guard(overwrite or isNone(attributes.min)) algorithm
          attributes.min := min_binding;
        then attributes;

        case VAR_ATTR_INT() guard(overwrite or isNone(attributes.min)) algorithm
          attributes.min := min_binding;
        then attributes;

        case VAR_ATTR_ENUMERATION() guard(overwrite or isNone(attributes.min)) algorithm
          attributes.min := min_binding;
        then attributes;

        else attributes;
      end match;
    end setMin;

    function setMax
      input output VariableAttributes attributes;
      input Option<Expression> max_val;
      input Boolean overwrite = false;
    protected
      Option<Binding> max_binding = Util.applyOption(max_val, expToGeneratedBinding);
    algorithm
      attributes := match attributes

        case VAR_ATTR_REAL() guard(overwrite or isNone(attributes.max)) algorithm
          attributes.max := max_binding;
        then attributes;

        case VAR_ATTR_INT() guard(overwrite or isNone(attributes.max)) algorithm
          attributes.max := max_binding;
        then attributes;

        case VAR_ATTR_ENUMERATION() guard(overwrite or isNone(attributes.max)) algorithm
          attributes.max := max_binding;
        then attributes;

        else attributes;
      end match;
    end setMax;

    function merge
      "Merges the attributes from src into dst. Used by inlining to carry the
       attributes declared on a function input/output (src) onto the model
       variable (dst) that is bound to it, so they are not lost when the call is
       replaced by the function body (see #15947). The model variable wins for
       any scalar attribute that is already set; for min/max the tightest bound
       wins."
      input output VariableAttributes dst;
      input VariableAttributes src;
    algorithm
      dst := match (dst, src)
        case (VAR_ATTR_REAL(), VAR_ATTR_REAL()) algorithm
          dst.quantity    := mergeOpt(dst.quantity, src.quantity);
          dst.unit        := mergeOpt(dst.unit, src.unit);
          dst.displayUnit := mergeOpt(dst.displayUnit, src.displayUnit);
          dst.min         := tightestBound(dst.min, src.min, true);
          dst.max         := tightestBound(dst.max, src.max, false);
          dst.start       := mergeOpt(dst.start, src.start);
          dst.fixed       := mergeOpt(dst.fixed, src.fixed);
          dst.nominal     := mergeOpt(dst.nominal, src.nominal);
        then dst;

        case (VAR_ATTR_INT(), VAR_ATTR_INT()) algorithm
          dst.quantity    := mergeOpt(dst.quantity, src.quantity);
          dst.min         := tightestBound(dst.min, src.min, true);
          dst.max         := tightestBound(dst.max, src.max, false);
          dst.start       := mergeOpt(dst.start, src.start);
          dst.fixed       := mergeOpt(dst.fixed, src.fixed);
        then dst;

        case (VAR_ATTR_BOOL(), VAR_ATTR_BOOL()) algorithm
          dst.quantity    := mergeOpt(dst.quantity, src.quantity);
          dst.start       := mergeOpt(dst.start, src.start);
          dst.fixed       := mergeOpt(dst.fixed, src.fixed);
        then dst;

        case (VAR_ATTR_STRING(), VAR_ATTR_STRING()) algorithm
          dst.quantity    := mergeOpt(dst.quantity, src.quantity);
          dst.start       := mergeOpt(dst.start, src.start);
          dst.fixed       := mergeOpt(dst.fixed, src.fixed);
        then dst;

        case (VAR_ATTR_ENUMERATION(), VAR_ATTR_ENUMERATION()) algorithm
          dst.quantity    := mergeOpt(dst.quantity, src.quantity);
          dst.min         := mergeOpt(dst.min, src.min);
          dst.max         := mergeOpt(dst.max, src.max);
          dst.start       := mergeOpt(dst.start, src.start);
          dst.fixed       := mergeOpt(dst.fixed, src.fixed);
        then dst;

        else dst;
      end match;
    end merge;

    function mergeOpt
      "Keeps dst if it is already set, otherwise takes src."
      input output Option<Binding> dst;
      input Option<Binding> src;
    algorithm
      dst := if isSome(dst) then dst else src;
    end mergeOpt;

    function tightestBound
      "Picks the tighter of two bounds when both are constant numbers, otherwise
       keeps the already present (dst) bound. isMin = true for lower bounds
       (the larger value is tighter), false for upper bounds (the smaller value
       is tighter)."
      input Option<Binding> dst;
      input Option<Binding> src;
      input Boolean isMin;
      output Option<Binding> res;
    protected
      Binding db, sb;
      Expression de, se;
      Real dv, sv;
    algorithm
      if isNone(dst) then
        res := src;
      elseif isNone(src) then
        res := dst;
      else
        SOME(db) := dst;
        SOME(sb) := src;
        de := Binding.getTypedExp(db);
        se := Binding.getTypedExp(sb);
        // both bounds must be constant numbers to be able to compare them
        if Expression.isConstNumber(de) and Expression.isConstNumber(se) then
          dv := Expression.realValue(de);
          sv := Expression.realValue(se);
          if isMin then
            res := if sv > dv then src else dst;
          else
            res := if sv < dv then src else dst;
          end if;
        else
          res := dst;
        end if;
      end if;
    end tightestBound;

    function setStateSelect
      input output VariableAttributes attributes;
      input StateSelect stateSelect_val;
      input Boolean overwrite = false;
    algorithm
      attributes := match attributes

        case VAR_ATTR_REAL() guard(overwrite or isNone(attributes.stateSelect)) algorithm
          attributes.stateSelect := SOME(stateSelect_val);
        then attributes;

        else attributes;
      end match;
    end setStateSelect;

    function getStateSelect
      input VariableAttributes attributes;
      output StateSelect stateSelect;
    algorithm
      stateSelect := match attributes
        case VAR_ATTR_REAL(stateSelect = SOME(stateSelect)) then stateSelect;
        else StateSelect.DEFAULT;
      end match;
    end getStateSelect;

    function setTearingSelect
      input output VariableAttributes attributes;
      input TearingSelect tearingSelect_val;
      input Boolean overwrite = false;
    algorithm
      attributes := match attributes

        case VAR_ATTR_REAL() guard(overwrite or isNone(attributes.tearingSelect)) algorithm
          attributes.tearingSelect := SOME(tearingSelect_val);
        then attributes;

        else attributes;
      end match;
    end setTearingSelect;

    function getTearingSelect
      input VariableAttributes attributes;
      output TearingSelect tearingSelect;
    algorithm
      tearingSelect := match attributes
        case VAR_ATTR_REAL(tearingSelect = SOME(tearingSelect)) then tearingSelect;
        else TearingSelect.DEFAULT;
      end match;
    end getTearingSelect;

    function getUncertainty
      input VariableAttributes attributes;
      output Option<Uncertainty> uncertainty;
    algorithm
      uncertainty := match attributes
        case VAR_ATTR_REAL() then attributes.uncertainty;
        case VAR_ATTR_INT()  then attributes.uncertainty;
        else NONE();
      end match;
    end getUncertainty;

    function getMin
      input VariableAttributes attr;
      output Option<Expression> min;
    algorithm
      min := match attr
        case VAR_ATTR_REAL() then Util.applyOption(attr.min, Binding.getTypedExp);
        case VAR_ATTR_INT() then Util.applyOption(attr.min, Binding.getTypedExp);
        case VAR_ATTR_ENUMERATION() then Util.applyOption(attr.min, Binding.getTypedExp);
        else NONE();
      end match;
    end getMin;

    function getMax
      input VariableAttributes attr;
      output Option<Expression> max;
    algorithm
      max := match attr
        case VAR_ATTR_REAL() then Util.applyOption(attr.max, Binding.getTypedExp);
        case VAR_ATTR_INT() then Util.applyOption(attr.max, Binding.getTypedExp);
        case VAR_ATTR_ENUMERATION() then Util.applyOption(attr.max, Binding.getTypedExp);
        else NONE();
      end match;
    end getMax;

    function getNominal
      input VariableAttributes attr;
      output Option<Expression> nominal;
    algorithm
      nominal := match attr
        case VAR_ATTR_REAL() then Util.applyOption(attr.nominal, Binding.getTypedExp);
        else NONE();
      end match;
    end getNominal;

    function scalarizeReal
      input ExpressionIterator        quantity_iter "quantity";
      input ExpressionIterator        unit_iter "SI Unit for actual computation value";
      input ExpressionIterator        displayUnit_iter "SI Unit only for displaying";
      input ExpressionIterator        min_iter "Lower boundry";
      input ExpressionIterator        max_iter "Upper boundry";
      input ExpressionIterator        start_iter "start value";
      input ExpressionIterator        fixed_iter "fixed - true: default for parameter/constant, false - default for other variables";
      input ExpressionIterator        nominal_iter "nominal";
      input Option<StateSelect>       stateSelect "Priority to be selected as a state during index reduction";
      input Option<TearingSelect>     tearingSelect "Priority to be selected as an iteration variable during tearing";
      input Option<Uncertainty>       uncertainty "Attributes from data reconcilliation";
      input Option<Distribution>      distribution "ToDo: ???";
      input ExpressionIterator        binding_iter "A binding expression for certain types. E.G. parameters";
      input Option<Boolean>           isProtected "Defined in protected scope";
      input Option<Boolean>           finalPrefix "Defined as final";
      input Integer                   length "length of result";
      output list<VariableAttributes> scalar_attributes = {};
      output Boolean uniform;
    protected
      Option<Expression> quantity_e, unit_e, displayUnit_e, min_e, max_e, start_e, fixed_e, nominal_e, binding_e;
      ExpressionIterator quantity_loc = quantity_iter, unit_loc = unit_iter, displayUnit_loc = displayUnit_iter, min_loc = min_iter, max_loc = max_iter, start_loc = start_iter, fixed_loc = fixed_iter, nominal_loc = nominal_iter, binding_loc = binding_iter;
    algorithm
      uniform := length > 1 and List.all({quantity_iter, unit_iter, displayUnit_iter, min_iter, max_iter, start_iter, fixed_iter, nominal_iter, binding_iter}, ExpressionIterator.isUniform);
      for i in 1:(if uniform then 1 else length) loop
        (quantity_loc, quantity_e)     := ExpressionIterator.nextOpt(quantity_loc);
        (unit_loc, unit_e)             := ExpressionIterator.nextOpt(unit_loc);
        (displayUnit_loc, displayUnit_e) := ExpressionIterator.nextOpt(displayUnit_loc);
        (min_loc, min_e)               := ExpressionIterator.nextOpt(min_loc);
        (max_loc, max_e)               := ExpressionIterator.nextOpt(max_loc);
        (start_loc, start_e)           := ExpressionIterator.nextOpt(start_loc);
        (fixed_loc, fixed_e)           := ExpressionIterator.nextOpt(fixed_loc);
        (nominal_loc, nominal_e)       := ExpressionIterator.nextOpt(nominal_loc);
        (binding_loc, binding_e)       := ExpressionIterator.nextOpt(binding_loc);
        scalar_attributes := VAR_ATTR_REAL(
          Util.applyOption(quantity_e,     expToGeneratedBinding),
          Util.applyOption(unit_e,         expToGeneratedBinding),
          Util.applyOption(displayUnit_e,  expToGeneratedBinding),
          Util.applyOption(min_e,          expToGeneratedBinding),
          Util.applyOption(max_e,          expToGeneratedBinding),
          Util.applyOption(start_e,        expToGeneratedBinding),
          Util.applyOption(fixed_e,        expToGeneratedBinding),
          Util.applyOption(nominal_e,      expToGeneratedBinding),
          stateSelect, tearingSelect, uncertainty, distribution,
          Util.applyOption(binding_e,      expToGeneratedBinding),
          isProtected, finalPrefix) :: scalar_attributes;
      end for;
      scalar_attributes := if uniform then List.fill(listHead(scalar_attributes), length) else listReverseInPlace(scalar_attributes);
    end scalarizeReal;

    function scalarizeInt
      input ExpressionIterator        quantity_iter "quantity";
      input ExpressionIterator        min_iter "Lower boundry";
      input ExpressionIterator        max_iter "Upper boundry";
      input ExpressionIterator        start_iter "start value";
      input ExpressionIterator        fixed_iter "fixed - true: default for parameter/constant, false - default for other variables";
      input Option<Uncertainty>       uncertainty "Attributes from data reconcilliation";
      input Option<Distribution>      distribution "ToDo: ???";
      input ExpressionIterator        binding_iter "A binding expression for certain types. E.G. parameters";
      input Option<Boolean>           isProtected "Defined in protected scope";
      input Option<Boolean>           finalPrefix "Defined as final";
      input Integer                   length "length of result";
      output list<VariableAttributes> scalar_attributes = {};
      output Boolean uniform;
    protected
      Option<Expression> quantity_e, min_e, max_e, start_e, fixed_e, binding_e;
      ExpressionIterator quantity_loc = quantity_iter, min_loc = min_iter, max_loc = max_iter, start_loc = start_iter, fixed_loc = fixed_iter, binding_loc = binding_iter;
    algorithm
      uniform := length > 1 and List.all({quantity_iter, min_iter, max_iter, start_iter, fixed_iter, binding_iter}, ExpressionIterator.isUniform);
      for i in 1:(if uniform then 1 else length) loop
        (quantity_loc, quantity_e) := ExpressionIterator.nextOpt(quantity_loc);
        (min_loc, min_e)           := ExpressionIterator.nextOpt(min_loc);
        (max_loc, max_e)           := ExpressionIterator.nextOpt(max_loc);
        (start_loc, start_e)       := ExpressionIterator.nextOpt(start_loc);
        (fixed_loc, fixed_e)       := ExpressionIterator.nextOpt(fixed_loc);
        (binding_loc, binding_e)   := ExpressionIterator.nextOpt(binding_loc);
        scalar_attributes := VAR_ATTR_INT(
          Util.applyOption(quantity_e, expToGeneratedBinding),
          Util.applyOption(min_e,      expToGeneratedBinding),
          Util.applyOption(max_e,      expToGeneratedBinding),
          Util.applyOption(start_e,    expToGeneratedBinding),
          Util.applyOption(fixed_e,    expToGeneratedBinding),
          uncertainty, distribution,
          Util.applyOption(binding_e,  expToGeneratedBinding),
          isProtected, finalPrefix) :: scalar_attributes;
      end for;
      scalar_attributes := if uniform then List.fill(listHead(scalar_attributes), length) else listReverseInPlace(scalar_attributes);
    end scalarizeInt;

    function scalarizeBool
      input ExpressionIterator        quantity_iter "quantity";
      input ExpressionIterator        start_iter "start value";
      input ExpressionIterator        fixed_iter "fixed - true: default for parameter/constant, false - default for other variables";
      input ExpressionIterator        binding_iter "A binding expression for certain types. E.G. parameters";
      input Option<Boolean>           isProtected "Defined in protected scope";
      input Option<Boolean>           finalPrefix "Defined as final";
      input Integer                   length "length of result";
      output list<VariableAttributes> scalar_attributes = {};
      output Boolean uniform;
    protected
      Option<Expression> quantity_e, start_e, fixed_e, binding_e;
      ExpressionIterator quantity_loc = quantity_iter, start_loc = start_iter, fixed_loc = fixed_iter, binding_loc = binding_iter;
    algorithm
      uniform := length > 1 and List.all({quantity_iter, start_iter, fixed_iter, binding_iter}, ExpressionIterator.isUniform);
      for i in 1:(if uniform then 1 else length) loop
        (quantity_loc, quantity_e) := ExpressionIterator.nextOpt(quantity_loc);
        (start_loc, start_e)       := ExpressionIterator.nextOpt(start_loc);
        (fixed_loc, fixed_e)       := ExpressionIterator.nextOpt(fixed_loc);
        (binding_loc, binding_e)   := ExpressionIterator.nextOpt(binding_loc);
        scalar_attributes := VAR_ATTR_BOOL(
          Util.applyOption(quantity_e, expToGeneratedBinding),
          Util.applyOption(start_e,    expToGeneratedBinding),
          Util.applyOption(fixed_e,    expToGeneratedBinding),
          Util.applyOption(binding_e,  expToGeneratedBinding),
          isProtected, finalPrefix) :: scalar_attributes;
      end for;
      scalar_attributes := if uniform then List.fill(listHead(scalar_attributes), length) else listReverseInPlace(scalar_attributes);
    end scalarizeBool;

    function scalarizeClock
      input Option<Boolean>               isProtected "Defined in protected scope";
      input Option<Boolean>               finalPrefix "Defined as final";
      input Integer                       length "length of result";
      output list<VariableAttributes>     scalar_attributes = List.fill(VAR_ATTR_CLOCK(isProtected, finalPrefix), length);
      output Boolean uniform = true;
    end scalarizeClock;

    function scalarizeString
      input ExpressionIterator        quantity_iter "quantity";
      input ExpressionIterator        start_iter "start value";
      input ExpressionIterator        fixed_iter "fixed - true: default for parameter/constant, false - default for other variables";
      input ExpressionIterator        binding_iter "A binding expression for certain types. E.G. parameters";
      input Option<Boolean>           isProtected "Defined in protected scope";
      input Option<Boolean>           finalPrefix "Defined as final";
      input Integer                   length "length of result";
      output list<VariableAttributes> scalar_attributes = {};
      output Boolean uniform;
    protected
      Option<Expression> quantity_e, start_e, fixed_e, binding_e;
      ExpressionIterator quantity_loc = quantity_iter, start_loc = start_iter, fixed_loc = fixed_iter, binding_loc = binding_iter;
    algorithm
      uniform := length > 1 and List.all({quantity_iter, start_iter, fixed_iter, binding_iter}, ExpressionIterator.isUniform);
      for i in 1:(if uniform then 1 else length) loop
        (quantity_loc, quantity_e) := ExpressionIterator.nextOpt(quantity_loc);
        (start_loc, start_e)       := ExpressionIterator.nextOpt(start_loc);
        (fixed_loc, fixed_e)       := ExpressionIterator.nextOpt(fixed_loc);
        (binding_loc, binding_e)   := ExpressionIterator.nextOpt(binding_loc);
        scalar_attributes := VAR_ATTR_STRING(
          Util.applyOption(quantity_e, expToGeneratedBinding),
          Util.applyOption(start_e,    expToGeneratedBinding),
          Util.applyOption(fixed_e,    expToGeneratedBinding),
          Util.applyOption(binding_e,  expToGeneratedBinding),
          isProtected, finalPrefix) :: scalar_attributes;
      end for;
      scalar_attributes := if uniform then List.fill(listHead(scalar_attributes), length) else listReverseInPlace(scalar_attributes);
    end scalarizeString;

    function scalarizeEnumeration
      input ExpressionIterator        quantity_iter "quantity";
      input ExpressionIterator        min_iter "Lower boundry";
      input ExpressionIterator        max_iter "Upper boundry";
      input ExpressionIterator        start_iter "start value";
      input ExpressionIterator        fixed_iter "fixed - true: default for parameter/constant, false - default for other variables";
      input ExpressionIterator        binding_iter "A binding expression for certain types. E.G. parameters";
      input Option<Boolean>           isProtected "Defined in protected scope";
      input Option<Boolean>           finalPrefix "Defined as final";
      input Integer                   length "length of result";
      output list<VariableAttributes> scalar_attributes = {};
      output Boolean uniform;
    protected
      Option<Expression> quantity_e, min_e, max_e, start_e, fixed_e, binding_e;
      ExpressionIterator quantity_loc = quantity_iter, min_loc = min_iter, max_loc = max_iter, start_loc = start_iter, fixed_loc = fixed_iter, binding_loc = binding_iter;
    algorithm
      uniform := length > 1 and List.all({quantity_iter, min_iter, max_iter, start_iter, fixed_iter, binding_iter}, ExpressionIterator.isUniform);
      for i in 1:(if uniform then 1 else length) loop
        (quantity_loc, quantity_e) := ExpressionIterator.nextOpt(quantity_loc);
        (min_loc, min_e)           := ExpressionIterator.nextOpt(min_loc);
        (max_loc, max_e)           := ExpressionIterator.nextOpt(max_loc);
        (start_loc, start_e)       := ExpressionIterator.nextOpt(start_loc);
        (fixed_loc, fixed_e)       := ExpressionIterator.nextOpt(fixed_loc);
        (binding_loc, binding_e)   := ExpressionIterator.nextOpt(binding_loc);
        scalar_attributes := VAR_ATTR_ENUMERATION(
          Util.applyOption(quantity_e, expToGeneratedBinding),
          Util.applyOption(min_e,      expToGeneratedBinding),
          Util.applyOption(max_e,      expToGeneratedBinding),
          Util.applyOption(start_e,    expToGeneratedBinding),
          Util.applyOption(fixed_e,    expToGeneratedBinding),
          Util.applyOption(binding_e,  expToGeneratedBinding),
          isProtected, finalPrefix) :: scalar_attributes;
      end for;
      scalar_attributes := if uniform then List.fill(listHead(scalar_attributes), length) else listReverseInPlace(scalar_attributes);
    end scalarizeEnumeration;

    function scalarize
      input VariableAttributes attributes;
      input Integer length;
      output list<VariableAttributes> scalar_attributes = {};
      output Boolean uniform "every element got the same attribute record";
    algorithm
      (scalar_attributes, uniform) := match attributes
        case VAR_ATTR_REAL() then scalarizeReal(
          quantity_iter       = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.quantity,    Binding.getTypedExp)),
          unit_iter           = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.unit,        Binding.getTypedExp)),
          displayUnit_iter    = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.displayUnit, Binding.getTypedExp)),
          min_iter            = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.min,         Binding.getTypedExp)),
          max_iter            = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.max,         Binding.getTypedExp)),
          start_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.start,       Binding.getTypedExp)),
          fixed_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.fixed,       Binding.getTypedExp)),
          nominal_iter        = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.nominal,     Binding.getTypedExp)),
          stateSelect         = attributes.stateSelect,
          tearingSelect       = attributes.tearingSelect,
          uncertainty         = attributes.uncertainty,
          distribution        = attributes.distribution,
          binding_iter        = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.binding,     Binding.getTypedExp)),
          isProtected         = attributes.isProtected,
          finalPrefix         = attributes.finalPrefix,
          length              = length
        );

        case VAR_ATTR_INT() then scalarizeInt(
          quantity_iter       = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.quantity, Binding.getTypedExp)),
          min_iter            = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.min,      Binding.getTypedExp)),
          max_iter            = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.max,      Binding.getTypedExp)),
          start_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.start,    Binding.getTypedExp)),
          fixed_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.fixed,    Binding.getTypedExp)),
          uncertainty         = attributes.uncertainty,
          distribution        = attributes.distribution,
          binding_iter        = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.binding,  Binding.getTypedExp)),
          isProtected         = attributes.isProtected,
          finalPrefix         = attributes.finalPrefix,
          length              = length
        );

        case VAR_ATTR_BOOL() then scalarizeBool(
          quantity_iter       = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.quantity, Binding.getTypedExp)),
          start_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.start,    Binding.getTypedExp)),
          fixed_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.fixed,    Binding.getTypedExp)),
          binding_iter        = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.binding,  Binding.getTypedExp)),
          isProtected         = attributes.isProtected,
          finalPrefix         = attributes.finalPrefix,
          length              = length
        );

        case VAR_ATTR_CLOCK() then scalarizeClock(
          isProtected         = attributes.isProtected,
          finalPrefix         = attributes.finalPrefix,
          length              = length
        );

        case VAR_ATTR_STRING() then scalarizeString(
          quantity_iter       = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.quantity, Binding.getTypedExp)),
          start_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.start,    Binding.getTypedExp)),
          fixed_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.fixed,    Binding.getTypedExp)),
          binding_iter        = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.binding,  Binding.getTypedExp)),
          isProtected         = attributes.isProtected,
          finalPrefix         = attributes.finalPrefix,
          length              = length
        );

        case VAR_ATTR_ENUMERATION() then scalarizeEnumeration(
          quantity_iter       = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.quantity, Binding.getTypedExp)),
          min_iter            = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.min,      Binding.getTypedExp)),
          max_iter            = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.max,      Binding.getTypedExp)),
          start_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.start,    Binding.getTypedExp)),
          fixed_iter          = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.fixed,    Binding.getTypedExp)),
          binding_iter        = ExpressionIterator.fromExpOpt(Util.applyOption(attributes.binding,  Binding.getTypedExp)),
          isProtected         = attributes.isProtected,
          finalPrefix         = attributes.finalPrefix,
          length              = length
        );

        // kabdelhak: ToDo: need to discuss this case
        case VAR_ATTR_RECORD() then ({attributes}, false);

        else algorithm
          Error.terminate(getInstanceName() + "failed. Not yet handled: " + toString(attributes), sourceInfo());
        then fail();
      end match;
    end scalarize;

    function elemType
      input VariableAttributes attr;
      output Type ty;
    algorithm
      ty := match attr
        case VAR_ATTR_REAL()    then Type.REAL();
        case VAR_ATTR_INT()     then Type.INTEGER();
        case VAR_ATTR_BOOL()    then Type.BOOLEAN();
        case VAR_ATTR_CLOCK()   then Type.CLOCK();
        case VAR_ATTR_STRING()  then Type.STRING();
        // should probably add enumeration but currently the needed info is not stored here
        else algorithm
          Error.terminate(getInstanceName() + " cannot create type from attributes: " + toString(attr), sourceInfo());
        then fail();
      end match;
    end elemType;

  //protected
    function attributesToString
      input list<tuple<String, Option<Expression>>> tpl_list;
      input Option<StateSelect> stateSelect;
      input Option<TearingSelect> tearingSelect;
      output String str = "";
    protected
      list<String> buffer = {};
      String name;
    algorithm
      for tpl in tpl_list loop
        buffer := attributeToString(tpl, buffer);
      end for;

      buffer := stateSelectStringBuffer(stateSelect, buffer);
      buffer := tearingSelectStringBuffer(tearingSelect, buffer);

      buffer := listReverse(buffer);

      if not listEmpty(buffer) then
        name :: buffer := buffer;
        str := str + name;
        for name in buffer loop
          str := str + ", " + name;
        end for;
      end if;
    end attributesToString;

    function attributeToString
      "Creates an optional string for an optional attribute."
      input tuple<String, Option<Expression>> tpl;
      input output list<String> buffer;
    protected
      String name;
      Option<Expression> optAttr;
      Expression attr;
    algorithm
      (name, optAttr) := tpl;
      if isSome(optAttr) then
        SOME(attr) := optAttr;
        buffer := name + " = " + Expression.toString(attr) :: buffer;
      end if;
    end attributeToString;

    function stateSelectString
      input StateSelect stateSelect;
      output String str;
    algorithm
      str := match stateSelect
        case StateSelect.NEVER    then "StateSelect = never";
        case StateSelect.AVOID    then "StateSelect = avoid";
        case StateSelect.DEFAULT  then "StateSelect = default";
        case StateSelect.PREFER   then "StateSelect = prefer";
        case StateSelect.ALWAYS   then "StateSelect = always";
      end match;
    end stateSelectString;

    function tearingSelectString
      input TearingSelect tearingSelect;
      output String str;
    algorithm
      str := match tearingSelect
        case TearingSelect.NEVER    then "TearingSelect = never";
        case TearingSelect.AVOID    then "TearingSelect = avoid";
        case TearingSelect.DEFAULT  then "TearingSelect = default";
        case TearingSelect.PREFER   then "TearingSelect = prefer";
        case TearingSelect.ALWAYS   then "TearingSelect = always";
      end match;
    end tearingSelectString;

    function stateSelectStringBuffer
      input Option<StateSelect> optStateSelect;
      input output list<String> buffer;
    protected
      StateSelect stateSelect;
    algorithm
      if isSome(optStateSelect) then
        SOME(stateSelect) := optStateSelect;
        buffer := stateSelectString(stateSelect) :: buffer;
      end if;
    end stateSelectStringBuffer;

    function tearingSelectStringBuffer
      input Option<TearingSelect> optTearingSelect;
      input output list<String> buffer;
    protected
      TearingSelect tearingSelect;
    algorithm
      if isSome(optTearingSelect) then
        SOME(tearingSelect) := optTearingSelect;
        buffer := tearingSelectString(tearingSelect) :: buffer;
      end if;
    end tearingSelectStringBuffer;

  protected
    function createReal
      input list<tuple<String, Binding>> attrs;
      input Boolean isFinal;
      input SCode.Comment comment;
      output VariableAttributes attributes;
    protected
      String name;
      Binding b;
      Option<Binding> quantity = NONE(), unit = NONE(), displayUnit = NONE();
      Option<Binding> min = NONE(), max = NONE(), start = NONE(), fixed = NONE(), nominal = NONE();
      Option<StateSelect> state_select = NONE();
      Option<TearingSelect> tearing_select = NONE();
      Option<Uncertainty> uncertainty = NONE();
    algorithm
      for attr in attrs loop
        (name, b) := attr;
        () := match name
          case "displayUnit"    algorithm displayUnit   := createAttribute(b); then ();
          case "fixed"          algorithm fixed         := createAttribute(b); then ();
          case "max"            algorithm max           := createAttribute(b); then ();
          case "min"            algorithm min           := createAttribute(b); then ();
          case "nominal"        algorithm nominal       := createAttribute(b); then ();
          case "quantity"       algorithm quantity      := createAttribute(b); then ();
          case "start"          algorithm start         := createAttribute(b); then ();
          case "stateSelect"    algorithm state_select  := createStateSelect(b); then ();
          // TODO: VAR_ATTR_REAL has no field for unbounded (which should be named unbound).
          case "unbounded"      then ();
          case "unit"           algorithm unit := createAttribute(b); then ();
          case "uncertain"      algorithm uncertainty := createUncertainty(b); then ();

          // The attributes should already be type checked, so we shouldn't get any
          // unknown attributes here.
          else
            algorithm
              Error.terminate(getInstanceName() + " got unknown type attribute " + name, sourceInfo());
            then
              fail();
        end match;
      end for;
      tearing_select := createTearingSelect(comment);

      attributes := VariableAttributes.VAR_ATTR_REAL(
        quantity, unit, displayUnit, min, max, start, fixed, nominal,
        state_select, tearing_select, uncertainty, NONE(), NONE(), NONE(), SOME(isFinal));
    end createReal;

    function createInt
      input list<tuple<String, Binding>> attrs;
      input Boolean isFinal;
      output VariableAttributes attributes;
    protected
      String name;
      Binding b;
      Option<Binding> quantity = NONE(), min = NONE(), max = NONE();
      Option<Binding> start = NONE(), fixed = NONE();
    algorithm
      if listEmpty(attrs) and not isFinal then
        attributes := EMPTY_VAR_ATTR_INT;
      else
        for attr in attrs loop
          (name, b) := attr;

          () := match name
            case "quantity" algorithm quantity := createAttribute(b); then ();
            case "min"      algorithm min := createAttribute(b); then ();
            case "max"      algorithm max := createAttribute(b); then ();
            case "start"    algorithm start := createAttribute(b); then ();
            case "fixed"    algorithm fixed := createAttribute(b); then ();

            // The attributes should already be type checked, so we shouldn't get any
            // unknown attributes here.
            else
              algorithm
                Error.terminate(getInstanceName() + " got unknown type attribute " + name, sourceInfo());
              then
                fail();
          end match;
        end for;

        attributes := VariableAttributes.VAR_ATTR_INT(
          quantity, min, max, start, fixed,
          NONE(), NONE(), NONE(), NONE(), SOME(isFinal));
      end if;
    end createInt;

    function createBool
      input list<tuple<String, Binding>> attrs;
      input Boolean isFinal;
      output VariableAttributes attributes;
    protected
      String name;
      Binding b;
      Option<Binding> quantity = NONE(), start = NONE(), fixed = NONE();
    algorithm
      if listEmpty(attrs) and not isFinal then
        attributes := EMPTY_VAR_ATTR_BOOL;
      else
        for attr in attrs loop
          (name, b) := attr;

          () := match name
            case "quantity" algorithm quantity := createAttribute(b); then ();
            case "start"    algorithm start := createAttribute(b); then ();
            case "fixed"    algorithm fixed := createAttribute(b); then ();

            // The attributes should already be type checked, so we shouldn't get any
            // unknown attributes here.
            else
              algorithm
                Error.terminate(getInstanceName() + " got unknown type attribute " + name, sourceInfo());
              then
                fail();
          end match;
        end for;

        attributes := VariableAttributes.VAR_ATTR_BOOL(
          quantity, start, fixed, NONE(), NONE(), SOME(isFinal));
      end if;
    end createBool;

    function createString
      input list<tuple<String, Binding>> attrs;
      input Boolean isFinal;
      output VariableAttributes attributes;
    protected
      String name;
      Binding b;
      Option<Binding> quantity = NONE(), start = NONE(), fixed = NONE();
    algorithm
      if listEmpty(attrs) and not isFinal then
        attributes := EMPTY_VAR_ATTR_STRING;
      else
        for attr in attrs loop
          (name, b) := attr;

          () := match name
            case "quantity" algorithm quantity := createAttribute(b); then ();
            case "start"    algorithm start := createAttribute(b); then ();
            case "fixed"    algorithm fixed := createAttribute(b); then ();

            // The attributes should already be type checked, so we shouldn't get any
            // unknown attributes here.
            else
              algorithm
                Error.terminate(getInstanceName() + " got unknown type attribute " + name, sourceInfo());
              then
                fail();
          end match;
        end for;

        attributes := VariableAttributes.VAR_ATTR_STRING(
          quantity, start, fixed, NONE(), NONE(), SOME(isFinal));
      end if;
    end createString;

    function createEnum
      input list<tuple<String, Binding>> attrs;
      input Boolean isFinal;
      output VariableAttributes attributes;
    protected
      String name;
      Binding b;
      Option<Binding> quantity = NONE(), min = NONE(), max = NONE();
      Option<Binding> start = NONE(), fixed = NONE();
    algorithm
      if listEmpty(attrs) and not isFinal then
        attributes := EMPTY_VAR_ATTR_REAL;
      else
        for attr in attrs loop
          (name, b) := attr;

          () := match name
            case "fixed"       algorithm fixed := createAttribute(b); then ();
            case "max"         algorithm max := createAttribute(b); then ();
            case "min"         algorithm min := createAttribute(b); then ();
            case "quantity"    algorithm quantity := createAttribute(b); then ();
            case "start"       algorithm start := createAttribute(b); then ();

            // The attributes should already be type checked, so we shouldn't get any
            // unknown attributes here.
            else
              algorithm
                Error.terminate(getInstanceName() + " got unknown type attribute " + name, sourceInfo());
              then
                fail();
          end match;
        end for;

        attributes := VariableAttributes.VAR_ATTR_ENUMERATION(
          quantity, min, max, start, fixed, NONE(), NONE(), SOME(isFinal));
      end if;
    end createEnum;

    function createClock
      input Boolean isFinal;
      output VariableAttributes attributes = VAR_ATTR_CLOCK(NONE(), SOME(isFinal));
    end createClock;

    function createRecord
      input list<tuple<String, Binding>> attrs;
      input UnorderedMap<String, Integer> indexMap;
      input list<Variable> children;
      input Boolean isFinal;
      output VariableAttributes attributes;
    protected
      array<VariableAttributes> childrenAttr = arrayCreate(listLength(children), EMPTY_VAR_ATTR_REAL);
      Integer index;
    algorithm
      for var in children loop
        () := match UnorderedMap.get(ComponentRef.firstName(var.name), indexMap)
          case SOME(index) algorithm
            childrenAttr[index] := create(var.typeAttributes, var.ty, var.attributes, var.children, var.comment);
          then ();
          else ();
        end match;
      end for;
      attributes := VAR_ATTR_RECORD(indexMap, childrenAttr);
    end createRecord;

    function createAttribute
      input Binding binding;
      output Option<Binding> attribute = SOME(binding);
    end createAttribute;

    function createStateSelect
      input Binding binding;
      output Option<StateSelect> stateSelect;
    protected
      Expression exp = Binding.getTypedExp(binding);
      String name;
    algorithm
      name := getStateSelectName(exp);
      stateSelect := SOME(lookupStateSelectMember(name));
    end createStateSelect;

    function getStateSelectName
      input Expression exp;
      output String name;
    protected
      Expression arg;
      InstNode node;
      Call call;
      list<Expression> rest;
    algorithm
      name := match exp
        case Expression.ENUM_LITERAL() then exp.name;
        case Expression.CREF(cref = ComponentRef.CREF()) then ComponentRef.nodeName(exp.cref);
        case Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR()) then getStateSelectName(call.exp);
        case Expression.CALL(call = call as Call.TYPED_CALL(arguments = arg::_))
          guard(AbsynUtil.pathString(Function.nameConsiderBuiltin(call.fn)) == "fill")
        then getStateSelectName(arg);
        case Expression.ARRAY() algorithm
          arg :: rest := arrayList(exp.elements);
          if not (listEmpty(rest) or List.all(rest, function Expression.isEqual(exp2=arg))) then
            Error.terminate(getInstanceName() +
              " cannot handle array StateSelect with different values yet:" + Expression.toString(exp), sourceInfo());
            fail();
          end if;
        then getStateSelectName(arg);
        else algorithm
          Error.terminate(getInstanceName() +
            " got invalid StateSelect expression " + Expression.toString(exp), sourceInfo());
        then fail();
      end match;
    end getStateSelectName;

    function lookupStateSelectMember
      input String name;
      output StateSelect stateSelect;
    algorithm
      stateSelect := match name
        case "never"    then StateSelect.NEVER;
        case "avoid"    then StateSelect.AVOID;
        case "default"  then StateSelect.DEFAULT;
        case "prefer"   then StateSelect.PREFER;
        case "always"   then StateSelect.ALWAYS;
        else
          algorithm
            Error.terminate(getInstanceName() + " got unknown StateSelect literal " + name, sourceInfo());
          then
            fail();
      end match;
    end lookupStateSelectMember;

    function createUncertainty
      input Binding binding;
      output Option<Uncertainty> uncertainty;
    protected
      Expression exp = Expression.arrayFirstScalar(Binding.getTypedExp(binding));
      String name;
    algorithm
      name := match exp
        case Expression.ENUM_LITERAL() then exp.name;
        case Expression.CREF(cref = ComponentRef.CREF()) then ComponentRef.nodeName(exp.cref);
        else algorithm
          Error.terminate(getInstanceName() +
            " got invalid Uncertainty expression " + Expression.toString(exp), sourceInfo());
        then fail();
      end match;

      uncertainty := SOME(match name
        case "given"      then Uncertainty.GIVEN;
        case "sought"     then Uncertainty.SOUGHT;
        case "refine"     then Uncertainty.REFINE;
        case "propagate"  then Uncertainty.PROPAGATE;
        else algorithm
          Error.terminate(getInstanceName() + " got unknown Uncertainty literal " + name, sourceInfo());
        then fail();
      end match);
    end createUncertainty;

    function createTearingSelect
      "__OpenModelica_tearingSelect is an annotation and has to be extracted from the comment."
      input SCode.Comment cmt;
      output Option<TearingSelect> tearingSelect = NONE();
    protected
      Option<SCode.Annotation> opt_anno;
      SCode.Annotation anno;
      SCode.Mod mod;
      Option<Absyn.Exp> opt_val;
      Absyn.Exp val;
      String name;
      SourceInfo info;
    algorithm
      opt_anno := SCodeUtil.commentAnnotation(cmt);

      if isNone(opt_anno) then
        // No annotation.
        return;
      end if;

      SOME(anno) := opt_anno;
      mod := SCodeUtil.lookupAnnotation(anno, "__OpenModelica_tearingSelect");

      if SCodeUtil.isEmptyMod(mod) then
        mod := SCodeUtil.lookupAnnotation(anno, "tearingSelect");

        if not SCodeUtil.isEmptyMod(mod) then
          Error.addSourceMessage(Error.DEPRECATED_EXPRESSION,
            {"tearingSelect", "__OpenModelica_tearingSelect"}, SCodeUtil.getModifierInfo(mod));
        end if;
      end if;

      opt_val := SCodeUtil.getModifierBinding(mod);

      if isNone(opt_val) then
        // Annotation exists but has no value.
        return;
      end if;

      SOME(val) := opt_val;
      info := SCodeUtil.getModifierInfo(mod);
      name := getTearingSelectName(val, info);
      tearingSelect := lookupTearingSelectMember(name);

      if isNone(tearingSelect) then
        Error.addSourceMessage(Error.UNKNOWN_ANNOTATION_VALUE, {Dump.printExpStr(val), "__OpenModelica_tearingSelect"}, info);
      end if;
    end createTearingSelect;

    function getTearingSelectName
      input Absyn.Exp exp;
      input SourceInfo info;
      output String name;
    algorithm
      name := match exp
        // TearingSelect.name
        case Absyn.Exp.CREF(componentRef =
               Absyn.ComponentRef.CREF_QUAL(name = "TearingSelect", subscripts = {}, componentRef =
                 Absyn.ComponentRef.CREF_IDENT(name = name, subscripts = {})))
          then name;

        // Single name without the TearingSelect prefix is deprecated and no longer accepted.
        case Absyn.Exp.CREF(componentRef = Absyn.ComponentRef.CREF_IDENT(name = name, subscripts = {}))
          algorithm
            Error.addSourceMessage(Error.DEPRECATED_EXPRESSION, {name, "TearingSelect." + name}, info);
          then
            "";

        else "";
      end match;
    end getTearingSelectName;

    function lookupTearingSelectMember
      input String name;
      output Option<TearingSelect> tearingSelect;
    algorithm
      tearingSelect := match name
        case "never"    then SOME(TearingSelect.NEVER);
        case "avoid"    then SOME(TearingSelect.AVOID);
        case "default"  then SOME(TearingSelect.DEFAULT);
        case "prefer"   then SOME(TearingSelect.PREFER);
        case "always"   then SOME(TearingSelect.ALWAYS);
        else NONE();
      end match;
    end lookupTearingSelectMember;

    function expToGeneratedBinding
      input Expression exp;
      output Binding binding = Binding.makeFlat(exp, Variability.CONSTANT, Source.GENERATED, Absyn.dummyInfo);
    end expToGeneratedBinding;
  end VariableAttributes;

  constant VariableAttributes EMPTY_VAR_ATTR_REAL         = VAR_ATTR_REAL(NONE(),NONE(),NONE(), NONE(), NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE());
  constant VariableAttributes EMPTY_VAR_ATTR_INT          = VAR_ATTR_INT(NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE());
  constant VariableAttributes EMPTY_VAR_ATTR_BOOL         = VAR_ATTR_BOOL(NONE(),NONE(),NONE(),NONE(),NONE(),NONE());
  constant VariableAttributes EMPTY_VAR_ATTR_CLOCK        = VAR_ATTR_CLOCK(NONE(),NONE());
  constant VariableAttributes EMPTY_VAR_ATTR_STRING       = VAR_ATTR_STRING(NONE(),NONE(),NONE(),NONE(),NONE(),NONE());
  constant VariableAttributes EMPTY_VAR_ATTR_ENUMERATION  = VAR_ATTR_ENUMERATION(NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE(),NONE());

  type StateSelect = enumeration(NEVER, AVOID, DEFAULT, PREFER, ALWAYS);
  type TearingSelect = enumeration(NEVER, AVOID, DEFAULT, PREFER, ALWAYS);
  type Uncertainty = enumeration(GIVEN, SOUGHT, REFINE, PROPAGATE);

  uniontype Distribution
    record DISTRIBUTION
      Expression name;
      Expression params;
      Expression paramNames;
    end DISTRIBUTION;
  end Distribution;

  uniontype Annotations
    record ANNOTATIONS
      "all annotations that are vendor specific
      note: doesn't include __OpenModelica_tearingSelect, this is considered a first class attribute"
      Boolean hideResult;
      Boolean resizable;
      Boolean fixedSize "a resizable parameter that keeps its value, it cannot be changed after translation";
      Boolean optimizable;
      Option<OptimizerExpression> optimizerExpression;
    end ANNOTATIONS;

    function create
      input SCode.Comment comment;
      input Attributes attributes;
      input ComponentRef name;
      output Annotations annotations = EMPTY_ANNOTATIONS;
    protected
      SCode.Mod mod;
      Boolean b;
    algorithm
      // set if it was set globally
      if attributes.isResizable then
        annotations.resizable := true;
        annotations.fixedSize := Util.getOptionOrDefault(SCodeUtil.getEvaluateAnnotation(comment), false)
          or InstNode.isDeclaredConstant(ComponentRef.node(name));
      end if;

      () := match comment
        case SCode.COMMENT(annotation_=SOME(SCode.ANNOTATION(modification=mod as SCode.MOD()))) algorithm
          for submod in mod.subModLst loop
            () := match submod
              case SCode.NAMEMOD(ident = "HideResult", mod = SCode.MOD(binding = SOME(Absyn.BOOL(true)))) algorithm
                annotations.hideResult := true;
              then ();
              case SCode.NAMEMOD(ident = "__OpenModelica_resizable", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.resizable := b;
              then ();
              case SCode.NAMEMOD(ident = "optimizable", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizable := b;
              then ();

              // TODO: check for conflicting annotations?
              case SCode.NAMEMOD(ident = "isMayer", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.MAYER);
              then ();
              case SCode.NAMEMOD(ident = "isLagrange", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.LAGRANGE);
              then ();
              case SCode.NAMEMOD(ident = "isConstraint", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.PATH_CONSTRAINT);
              then ();
              case SCode.NAMEMOD(ident = "isInitialConstraint", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.INITIAL_CONSTRAINT);
              then ();
              case SCode.NAMEMOD(ident = "isFinalConstraint", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.FINAL_CONSTRAINT);
              then ();
              case SCode.NAMEMOD(ident = "isInitialTime", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.INITIAL_TIME);
              then ();
              case SCode.NAMEMOD(ident = "isFinalTime", mod = SCode.MOD(binding = SOME(Absyn.BOOL(b)))) algorithm
                annotations.optimizerExpression := SOME(OptimizerExpression.FINAL_TIME);
              then ();
              else ();
            end match;
          end for;
        then ();
        else ();
      end match;
    end create;
  end Annotations;

  // TODO: how to use Initial or Final state? - better state-pair Real x_0 = x (initialState = true);  -> binding only for initial time / optimizer?
  type OptimizerExpression = enumeration(MAYER, LAGRANGE, PATH_CONSTRAINT, INITIAL_CONSTRAINT, FINAL_CONSTRAINT, INITIAL_TIME, FINAL_TIME);

  constant Annotations EMPTY_ANNOTATIONS = ANNOTATIONS(false, false, false, false, NONE());

  annotation(__OpenModelica_Interface="nf_frontend");
end NFBackendExtension;

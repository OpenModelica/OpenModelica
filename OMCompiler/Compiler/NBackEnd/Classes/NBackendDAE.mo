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

encapsulated uniontype NBackendDAE
"file:        NBackendDAE.mo
 package:     NBackendDAE
 description: This file contains the main data type for the backend containing
              all data. It further contains the lower and solve main function.
"
public
  import Absyn;
  import BVariable = NBVariable;
  import DAE;
  import BEquation = NBEquation;
  import NBEquation.{Equation, EquationPointer, EquationPointers, EqData, EquationAttributes, EquationKind, IfEquationBody, Iterator};
  import NBVariable.{VariablePointer, VariablePointers, VarData};
  import DataReconciliation = NBDataReconciliation;
  import Evaluation = NBEvaluation;
  import Events = NBEvents;
  import Jacobian = NBJacobian;
  import Partitioning = NBPartitioning;
  import StrongComponent = NBStrongComponent;
  import NBStrongComponent.CountCollector;
  import NBPartition;
  import NBPartition.Partition;

protected
  import PointerWeak;
  // Old Frontend imports
  import Absyn.Path;

  // New Frontend imports
  import Algorithm = NFAlgorithm;
  import NFBackendExtension.{Annotations, BackendInfo, VariableAttributes, VariableKind};
  import Binding = NFBinding;
  import Call = NFCall;
  import Class = NFClass;
  import ComplexType = NFComplexType;
  import ComponentRef = NFComponentRef;
  import ConvertDAE = NFConvertDAE;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import FEquation = NFEquation;
  import FlatModel = NFFlatModel;
  import NFFunction.Function;
  import InstNode = NFInstNode.InstNode;
  import NFInstNode;
  import MutableWeak;
  import Prefixes = NFPrefixes;
  import SimplifyExp = NFSimplifyExp;
  import Statement = NFStatement;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Variable = NFVariable;
  import RangeIterator = NFRangeIterator;

  // New Backend imports
  import Adjacency = NBAdjacency;
  import Alias = NBAlias;
  import BackendDAE = NBackendDAE;
  import Bindings = NBBindings;
  import Causalize = NBCausalize;
  import DAEMode = NBDAEMode;
  import DetectStates = NBDetectStates;
  import Differentiate = NBDifferentiate;
  import FunctionAlias = NBFunctionAlias;
  import Initialization = NBInitialization;
  import Inline = NBInline;
  import NBJacobian.JacobianType;
  import Module = NBModule;
  import Resizable = NBResizable;
  import Solve = NBSolve;
  import Tearing = NBTearing;

  // Util imports
  import ClockIndexes;
  import ElementSource;
  import Error;
  import ExecStat;
  import Flags;
  import SCode;
  import StringUtil;
  import System;

public
  record MAIN
    list<Partition> ode                   "Partitions for differential-algebraic equations";
    list<Partition> algebraic             "Partitions for algebraic equations";
    list<Partition> ode_event             "Partitions for differential-algebraic event iteration";
    list<Partition> alg_event             "Partitions for algebraic event iteration";
    list<Partition> clocked               "Clocked Partitions";
    list<Partition> init                  "Partitions for initialization";
    Option<list<Partition>> init_0        "Partitions for initialization with lambda = 0 (homotopy)";
    // add init_1 for lambda = 1? (test for efficency)
    Option<list<Partition>> dae           "Partitions for dae mode";
    list<StrongComponent> parameters      "explicitly solved bindings of the primary parameters in evaluation order, computed before the initialization";

    VarData varData                       "Variable data";
    EqData eqData                         "Equation data";

    Events.EventInfo eventInfo            "contains time and state events";
    Partitioning.ClockedInfo clockedInfo  "contains information about clocked partitions";
    UnorderedMap<Path, Function> funcMap  "Function bodies";
    Option<DataReconciliation.ReconciliationData> dataReconciliation "set by the data reconciliation module";
    ExtraInfo info;
  end MAIN;

  record JACOBIAN
    String name                       "unique matrix name";
    JacobianType jacType              "type of jacobian";
    VarData varData                   "Variable data";
    array<StrongComponent> comps      "the sorted equations";
    Adjacency.Matrix sparsity         "new sparsity pattern";
    Boolean isAdjoint                 "is this an adjoint jacobian?";
  end JACOBIAN;

  record HESSIAN
    VarData varData "Variable data";
    EqData eqData   "Equation data";
  end HESSIAN;

  uniontype ExtraInfo "extra information that we should send around with the DAE"
    record EXTRA_INFO
      String description        "the model description string";
      String fileNamePrefix     "the model name to be used in the dumps";
      Option<String> simflags   "the simulation flags, data reconciliation reads the -sx csv file";
      Absyn.Program program     "to resolve modelica:// uris";
    end EXTRA_INFO;

    function empty
      output ExtraInfo info = EXTRA_INFO("", "", NONE(), Absyn.PROGRAM({}, Absyn.TOP()));
    end empty;
  end ExtraInfo;

  function getExtraInfo
    input BackendDAE bdae;
    output ExtraInfo info;
  algorithm
    info := match bdae
      case MAIN() then bdae.info;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed because only the main backend DAE has extra info."});
      then fail();
    end match;
  end getExtraInfo;

  function toString
    input BackendDAE bdae;
    input output String str = "";
  algorithm
    str := match bdae
      local
        String tmp = "";

      case MAIN()
        algorithm
          if not Flags.isSet(Flags.BLT_DUMP) or (listEmpty(bdae.ode) and listEmpty(bdae.algebraic) and listEmpty(bdae.ode_event) and listEmpty(bdae.alg_event) and listEmpty(bdae.clocked) and listEmpty(bdae.init) and isNone(bdae.dae)) then
            tmp := StringUtil.headline_1("BackendDAE: " + str) + "\n";
            tmp := tmp +  VarData.toString(bdae.varData, 2) + "\n" +
                          EqData.toString(bdae.eqData, 1);
          else
            tmp := tmp + Partition.toStringList(bdae.ode, "[ODE] Differential-Algebraic: " + str);
            tmp := tmp + Partition.toStringList(bdae.algebraic, "[ALG] Algebraic: " + str);
            tmp := tmp + Partition.toStringList(bdae.ode_event, "[ODE_EVENT] Event Handling: " + str);
            tmp := tmp + Partition.toStringList(bdae.alg_event, "[ALG_EVENT] Event Handling: " + str);
            tmp := tmp + Partition.toStringList(bdae.clocked, "[CLOCKED] Event Handling: " + str);
            tmp := tmp + Partition.toStringList(bdae.init, "[INI] Initialization: " + str);
            if isSome(bdae.init_0) then
              tmp := tmp + Partition.toStringList(Util.getOption(bdae.init_0), "[INI_0] Initialization Lambda=0: " + str);
            end if;
            if isSome(bdae.dae) then
              tmp := tmp + Partition.toStringList(Util.getOption(bdae.dae), "[DAE] DAEMode: " + str);
            end if;
          end if;
          tmp := tmp + Events.EventInfo.toString(bdae.eventInfo);
          tmp := tmp + Partitioning.ClockedInfo.toString(bdae.clockedInfo);
      then tmp;

      case JACOBIAN() algorithm
        tmp := StringUtil.headline_1(Jacobian.jacobianTypeString(bdae.jacType) + " Jacobian " + bdae.name + ": " + str) + "\n";
        tmp := tmp + BVariable.VarData.toString(bdae.varData, 1);
        for i in 1:arrayLength(bdae.comps) loop
          tmp := tmp + StrongComponent.toString(bdae.comps[i], i) + "\n";
        end for;
        tmp := tmp + Adjacency.Matrix.toString(bdae.sparsity);
      then tmp;

      case HESSIAN() then StringUtil.headline_1("Hessian: " + str) + "\n" +
                              VarData.toString(bdae.varData, 1) + "\n" +
                              EqData.toString(bdae.eqData, 1);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end toString;

  function getVarData
    input BackendDAE bdae;
    output VarData varData;
  algorithm
    varData := match bdae
      case MAIN()     then bdae.varData;
      case JACOBIAN() then bdae.varData;
      case HESSIAN()  then bdae.varData;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end getVarData;

  function setVarData
    input output BackendDAE bdae;
    input VarData varData;
  algorithm
    bdae := match bdae
      case MAIN()     algorithm bdae.varData := varData; then bdae;
      case JACOBIAN() algorithm bdae.varData := varData; then bdae;
      case HESSIAN()  algorithm bdae.varData := varData; then bdae;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end setVarData;

  function getIsAdjoint
    input BackendDAE bdae;
    output Boolean isAdjoint;
  algorithm
    isAdjoint := match bdae
      case JACOBIAN(isAdjoint = isAdjoint) then isAdjoint;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed! Only the record type JACOBIAN() has a jacobian."});
      then fail();
    end match;
  end getIsAdjoint;

  function getFunctionMap
    input BackendDAE bdae;
    output UnorderedMap<Path, Function> funcMap;
  algorithm
    funcMap := match bdae
      case MAIN() then bdae.funcMap;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed! Only the record type MAIN() has a function map."});
      then fail();
    end match;
  end getFunctionMap;

  function sizes
    input BackendDAE bdae;
    output tuple<Integer, Integer> varSizes "scal, arr";
    output tuple<Integer, Integer> eqnSizes "scal, arr";
  algorithm
    (varSizes, eqnSizes) := match bdae
      case MAIN() then ((VarData.scalarSize(bdae.varData, true), VarData.size(bdae.varData)), (EqData.scalarSize(bdae.eqData, true), EqData.size(bdae.eqData)));
      else ((0, 0), (0, 0));
    end match;
  end sizes;

  function lower
    "This function transforms the FlatModel structure to BackendDAE."
    input FlatModel flatModel;
    input UnorderedMap<Path, Function> funcMap;
    input String fileNamePrefix;
    input Option<String> simflags;
    input Absyn.Program program;
    output BackendDAE bdae;
  protected
    VarData variableData;
    EqData equationData;
    Events.EventInfo eventInfo = Events.EventInfo.empty();
    Partitioning.ClockedInfo clockedInfo = Partitioning.ClockedInfo.new();
    FlatModel flat = FlatModel.mapExp(flatModel, lowerExp);
    String description;
  algorithm
    flat := splitRaggedVariables(flat);
    description := match ElementSource.getOptComment(flatModel.source)
      case SOME(SCode.COMMENT(comment = SOME(description))) then description;
      else "";
    end match;
    variableData := lowerVariableData(continuousImplicitDiscretes(flat.variables, listAppend(flat.equations, flat.initialEquations),
      listAppend(flat.algorithms, flat.initialAlgorithms)));
    (equationData, variableData) := lowerEquationData(flat.equations, flat.algorithms, flat.initialEquations, flat.initialAlgorithms, variableData);
    bdae := MAIN({}, {}, {}, {}, {}, {}, NONE(), NONE(), {}, variableData, equationData, eventInfo, clockedInfo, lowerFunctions(funcMap), NONE(),
      EXTRA_INFO(description, fileNamePrefix, simflags, program));
  end lower;

  function lowerExp
    "Expressions of the flat model for the backend: function pointers become partial
    applications (lowerFunctionPointer), literal index slices become ranges
    (lowerSliceRanges)."
    input output Expression exp;
  algorithm
    exp := Expression.map(exp, lowerFunctionPointer);
    exp := Expression.map(exp, lowerSliceRanges);
  end lowerExp;

  function lowerSliceRanges
    "The frontend evaluates slices of known size such as T[2:n-1] to literal index
    arrays T[{2, 3, ..., 19}]. Turn them back into ranges, so the slice stays an
    iteration (elementwise Jacobian sparsity, size of the generated code)."
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.CREF() then Expression.CREF(exp.ty, ComponentRef.mapSubscripts(exp.cref, Subscript.sliceToRange));
      else exp;
    end match;
  end lowerSliceRanges;

  function lowerFunctionPointer
    "A function pointer such as f in solveOneNonlinearEquation(f, ...) is a cref to
    the function. Represent it as a function partial application without arguments,
    so it is not mistaken for a variable anywhere in the backend."
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.CREF(ty = Type.FUNCTION())
      then Expression.PARTIAL_FUNCTION_APPLICATION(exp.cref, {}, {}, exp.ty);
      else exp;
    end match;
  end lowerFunctionPointer;

  function splitRaggedVariables
    "A vectorized component array whose elements have arrays of different sizes gives a
    ragged variable, e.g. Real[3, {2, 3, 2}[$lay1]] lay.T. Every element of the outer
    dimensions becomes its own variable $RAG_k (Real[2], Real[3], Real[2]) and the
    for-equations over the outer dimensions are unrolled to address them.
    TODO: alias the original variable to the $RAG_k variables for the result."
    input output FlatModel flat;
  protected
    UnorderedMap<ComponentRef, RaggedVariable> map = UnorderedMap.new<RaggedVariable>(ComponentRef.hashStrip, ComponentRef.isEqualStrip);
    list<Variable> vars = {};
    Pointer<Integer> index = Pointer.create(0);
  algorithm
    for var in flat.variables loop
      vars := splitRaggedVariable(var, map, index, vars);
    end for;
    if UnorderedMap.isEmpty(map) then
      return;
    end if;
    flat.variables := list(Variable.mapExp(v, function replaceRaggedCrefs(map = map)) for v in listReverse(vars));
    flat.equations := splitRaggedEquations(flat.equations, map);
    flat.initialEquations := splitRaggedEquations(flat.initialEquations, map);
  end splitRaggedVariables;

  type RaggedVariable = tuple<Integer, UnorderedMap<String, ComponentRef>> "number of split dimensions, element variables by indices";

  function splitRaggedVariable
    "Splits along the leading dimensions up to the last one that a size depends on, e.g. for
    Real[2, {2, 3}[$w1], {{2, 3}, {1, 2, 2}}[$w1, $lay1]] w.lay.T along w and lay."
    input Variable var;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
    input Pointer<Integer> index;
    input output list<Variable> vars;
  protected
    list<ComponentRef> parts;
    list<String> iter_names = {};
    list<Dimension> dims, inner_dims;
    list<list<Integer>> elements;
    UnorderedMap<String, ComponentRef> crefs;
    Integer split_count = 0, pos = 0;
    Variable aux;
    InstNode node;
    UnorderedMap<String, Expression> values;
    Type ty;
  algorithm
    parts := ComponentRef.toListReverse(var.name, false);
    for part in List.firstN(parts, listLength(parts) - 1) loop
      for d in 1:Type.dimensionCount(ComponentRef.nodeType(part)) loop
        iter_names := "$" + InstNode.name(ComponentRef.node(part)) + intString(d) :: iter_names;
      end for;
    end for;
    iter_names := listReverse(iter_names);
    dims := Type.arrayDims(var.ty);
    if listEmpty(iter_names) or Type.isComplex(Type.arrayElementType(var.ty)) then
      vars := var :: vars;
      return;
    end if;

    for d in dims loop
      split_count := max(split_count, Dimension.lastIteratorDependency(d, iter_names));
    end for;
    if split_count == 0 then
      vars := var :: vars;
      return;
    end if;

    elements := raggedElements(List.firstN(dims, split_count), iter_names);
    inner_dims := List.stripN(dims, split_count);
    crefs := UnorderedMap.new<ComponentRef>(stringHashDjb2, stringEq);
    for element in elements loop
      values := raggedValues(iter_names, element);
      ty := Type.liftArrayLeftList(Type.arrayElementType(var.ty),
        list(Dimension.fromExp(SimplifyExp.simplify(Expression.replaceIteratorsByName(Dimension.sizeExp(d), values)), NFPrefixes.Variability.CONSTANT) for d in inner_dims));
      Pointer.update(index, Pointer.access(index) + 1);
      node := InstNode.VAR_NODE(RAGGED_STR + "_" + intString(Pointer.access(index)), PointerWeak.downgrade(Pointer.createImmutable(NBVariable.DUMMY_VARIABLE)));
      aux := var;
      aux.name := ComponentRef.CREF(ComponentRef.storeNode(node), {}, ty, NFComponentRef.Origin.CREF, ComponentRef.EMPTY());
      aux.ty := ty;
      aux.binding := Binding.mapExpShallow(var.binding, function raggedElement(element = element, values = values));
      aux.typeAttributes := list((Util.tuple21(a), Binding.mapExpShallow(Util.tuple22(a), function raggedElement(element = element, values = values))) for a in var.typeAttributes);
      aux := Variable.setBooleanAnnotation("HideResult", true, aux);
      UnorderedMap.add(raggedKey(element), aux.name, crefs);
      vars := aux :: vars;
    end for;
    UnorderedMap.add(ComponentRef.stripSubscriptsAll(var.name), (split_count, crefs), map);
  end splitRaggedVariable;

  function raggedElements
    "all index tuples of the given dimensions, a size may depend on the indices before it"
    input list<Dimension> dims;
    input list<String> names;
    output list<list<Integer>> elements = {{}};
  protected
    list<list<Integer>> next;
    Integer size;
  algorithm
    for d in dims loop
      next := {};
      for e in elements loop
        size := Expression.toInteger(SimplifyExp.simplify(Expression.replaceIteratorsByName(Dimension.sizeExp(d), raggedValues(names, e))));
        for k in 1:size loop
          next := listAppend(e, {k}) :: next;
        end for;
      end for;
      elements := listReverse(next);
    end for;
  end raggedElements;

  function raggedValues
    input list<String> names;
    input list<Integer> element;
    output UnorderedMap<String, Expression> values;
  algorithm
    values := UnorderedMap.fromLists(List.firstN(names, listLength(element)), list(Expression.INTEGER(e) for e in element), stringHashDjb2, stringEq);
  end raggedValues;

  function raggedKey
    input list<Integer> element;
    output String key = stringDelimitList(list(intString(e) for e in element), ",");
  end raggedKey;

  constant String RAGGED_STR = "$RAG";

  function raggedElement
    "the element of a vectorized binding, e.g. array(e($lay1) for $lay1 in 1:3) -> e(2)"
    input output Expression exp;
    input list<Integer> element;
    input UnorderedMap<String, Expression> values;
  algorithm
    if Type.dimensionCount(Expression.typeOf(exp)) >= listLength(element) then
      for e in element loop
        exp := Expression.applySubscript(Subscript.INDEX(Expression.INTEGER(e)), exp);
      end for;
    end if;
    exp := SimplifyExp.simplify(Expression.replaceIteratorsByName(exp, values));
  end raggedElement;

  function replaceRaggedCrefs
    "lay[2].T[i] -> $RAG_2[i] for literal indices of the split dimensions"
    input output Expression exp;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
  algorithm
    exp := Expression.map(exp, function replaceRaggedCref(map = map));
  end replaceRaggedCrefs;

  function replaceRaggedCref
    input output Expression exp;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
  protected
    Integer split_count;
    UnorderedMap<String, ComponentRef> crefs;
    list<Subscript> subs, split_subs;
    ComponentRef cref;
  algorithm
    exp := match exp
      case Expression.CREF() guard(UnorderedMap.contains(exp.cref, map)) algorithm
        (split_count, crefs) := UnorderedMap.getOrFail(exp.cref, map);
        subs := ComponentRef.subscriptsAllFlat(exp.cref);
        if listLength(subs) < split_count then
          return;
        end if;
        (split_subs, subs) := List.split(subs, split_count);
        if not List.all(split_subs, Subscript.isLiteral) then
          return;
        end if;
        cref := ComponentRef.setSubscripts(subs, UnorderedMap.getOrFail(raggedKey(list(Subscript.toInteger(o) for o in split_subs)), crefs));
      then Expression.CREF(ComponentRef.getSubscriptedType(cref), cref);
      else exp;
    end match;
  end replaceRaggedCref;

  function splitRaggedEquations
    input list<FEquation> eqns;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
    output list<FEquation> result = {};
  algorithm
    for eqn in eqns loop
      result := splitRaggedEquation(eqn, map, result);
    end for;
    result := listReverse(result);
  end splitRaggedEquations;

  function splitRaggedEquation
    "unrolls for-equations whose iterator addresses an outer dimension of a ragged variable"
    input FEquation eqn;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
    input output list<FEquation> acc;
  protected
    RangeIterator range_iter;
    Expression range, val;
    UnorderedMap<String, Expression> values;
  algorithm
    acc := match eqn
      case FEquation.FOR(range = SOME(range))
        guard(FEquation.containsExpList(eqn.body, function Expression.contains(func = function isRaggedOuterIterator(iterator = eqn.iterator, map = map))))
        algorithm
          range_iter := RangeIterator.fromExp(SimplifyExp.simplify(range));
          while RangeIterator.hasNext(range_iter) loop
            (range_iter, val) := RangeIterator.next(range_iter);
            values := UnorderedMap.fromLists({InstNode.name(eqn.iterator)}, {val}, stringHashDjb2, stringEq);
            for body_eqn in FEquation.mapExpList(eqn.body, function Expression.replaceIteratorsByName(values = values)) loop
              acc := splitRaggedEquation(body_eqn, map, acc);
            end for;
          end while;
        then acc;

      case FEquation.FOR() algorithm
        eqn.body := splitRaggedEquations(eqn.body, map);
        eqn.range := Util.applyOption(eqn.range, function simplifyRaggedExp(map = map));
      then eqn :: acc;

      else FEquation.mapExp(eqn, function simplifyRaggedExp(map = map)) :: acc;
    end match;
  end splitRaggedEquation;

  function simplifyRaggedExp
    input output Expression exp;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
  algorithm
    if Expression.contains(exp, function isRaggedCref(map = map)) then
      exp := SimplifyExp.simplify(replaceRaggedCrefs(exp, map));
    elseif Expression.contains(exp, Expression.isSubscriptedExp) then
      // e.g. the range 1:{2, 3, 2}[2] of an unrolled inner loop
      exp := SimplifyExp.simplify(exp);
    end if;
  end simplifyRaggedExp;

  function isRaggedCref
    input Expression exp;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF() then UnorderedMap.contains(exp.cref, map);
      else false;
    end match;
  end isRaggedCref;

  function isRaggedOuterIterator
    input Expression exp;
    input InstNode iterator;
    input UnorderedMap<ComponentRef, RaggedVariable> map;
    output Boolean b = false;
  protected
    Integer split_count;
    list<Subscript> subs;
  algorithm
    b := match exp
      case Expression.CREF() guard(UnorderedMap.contains(exp.cref, map)) algorithm
        (split_count, _) := UnorderedMap.getOrFail(exp.cref, map);
        subs := ComponentRef.subscriptsAllFlat(exp.cref);
        if listLength(subs) < split_count then
          return;
        end if;
      then List.any(List.firstN(subs, split_count), function Subscript.containsExpShallow(func = function Expression.containsIterator(iterator = iterator)));
      else false;
    end match;
  end isRaggedOuterIterator;

  function continuousImplicitDiscretes
    "Real variables assigned in a when-equation are implicitly discrete. The frontend marks them before
    if-equations with parameter conditions are resolved, so a variable only assigned in a when-equation
    of an inactive branch would lose its derivative. Those are continuous."
    input output list<Variable> variables;
    input list<FEquation> equations;
    input list<Algorithm> algorithms;
  protected
    UnorderedSet<ComponentRef> assigned = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    for eq in equations loop
      collectWhenAssigned(eq, false, assigned);
    end for;
    for alg in algorithms loop
      collectWhenAssignedStmts(alg.statements, false, assigned);
    end for;
    variables := list(continuousIfUnassigned(var, assigned) for var in variables);
  end continuousImplicitDiscretes;

  function continuousIfUnassigned
    input output Variable var;
    input UnorderedSet<ComponentRef> assigned;
  algorithm
    if Variable.variability(var) == NFPrefixes.Variability.IMPLICITLY_DISCRETE and Type.isReal(Type.arrayElementType(var.ty))
      and not UnorderedSet.contains(ComponentRef.stripSubscriptsAll(var.name), assigned) then
      var := Variable.setVariability(var, NFPrefixes.Variability.CONTINUOUS);
    end if;
  end continuousIfUnassigned;

  function collectWhenAssigned
    input FEquation eq;
    input Boolean inWhen;
    input UnorderedSet<ComponentRef> assigned;
  algorithm
    () := match eq
      case FEquation.EQUALITY() guard(inWhen) algorithm
        for cref in UnorderedSet.toList(Expression.extractCrefs(eq.lhs)) loop
          UnorderedSet.add(ComponentRef.stripSubscriptsAll(cref), assigned);
        end for;
      then ();
      case FEquation.FOR() algorithm
        for e in eq.body loop collectWhenAssigned(e, inWhen, assigned); end for;
      then ();
      case FEquation.IF() algorithm
        for branch in eq.branches loop collectWhenAssignedBranch(branch, inWhen, assigned); end for;
      then ();
      case FEquation.WHEN() algorithm
        for branch in eq.branches loop collectWhenAssignedBranch(branch, true, assigned); end for;
      then ();
      else ();
    end match;
  end collectWhenAssigned;

  function collectWhenAssignedBranch
    input FEquation.Branch branch;
    input Boolean inWhen;
    input UnorderedSet<ComponentRef> assigned;
  algorithm
    () := match branch
      case FEquation.Branch.BRANCH() algorithm
        for e in branch.body loop collectWhenAssigned(e, inWhen, assigned); end for;
      then ();
      else ();
    end match;
  end collectWhenAssignedBranch;

  function collectWhenAssignedStmts
    input list<Statement> stmts;
    input Boolean inWhen;
    input UnorderedSet<ComponentRef> assigned;
  algorithm
    for stmt in stmts loop
      () := match stmt
        case Statement.ASSIGNMENT() guard(inWhen) algorithm
          for cref in UnorderedSet.toList(Expression.extractCrefs(stmt.lhs)) loop
            UnorderedSet.add(ComponentRef.stripSubscriptsAll(cref), assigned);
          end for;
        then ();
        case Statement.FOR() algorithm collectWhenAssignedStmts(stmt.body, inWhen, assigned); then ();
        case Statement.WHILE() algorithm collectWhenAssignedStmts(stmt.body, inWhen, assigned); then ();
        case Statement.IF() algorithm
          for branch in stmt.branches loop collectWhenAssignedStmts(Util.tuple22(branch), inWhen, assigned); end for;
        then ();
        case Statement.WHEN() algorithm
          for branch in stmt.branches loop collectWhenAssignedStmts(Util.tuple22(branch), true, assigned); end for;
        then ();
        else ();
      end match;
    end for;
  end collectWhenAssignedStmts;

  function main
    input output BackendDAE bdae;
  protected
    list<tuple<Module.wrapper, String>> preOptModules;
    list<tuple<Module.wrapper, String>> mainModules;
    list<tuple<Module.wrapper, String>> postOptModules;
    list<tuple<String, Real>> preOptClocks;
    list<tuple<String, Real>> mainClocks;
    list<tuple<String, Real>> postOptClocks;
    list<String> followEquations = Flags.getConfigStringList(Flags.DEBUG_FOLLOW_EQUATIONS);
    Option<UnorderedSet<String>> eq_filter_opt;
    list<DAE.InlineType> inline_types = {DAE.NORM_INLINE(), DAE.BUILTIN_EARLY_INLINE(), DAE.EARLY_INLINE(), DAE.DEFAULT_INLINE()};
    NBPartition.Kind kind;
  algorithm
    // if we filter dump for equations
    if listEmpty(followEquations) then
      eq_filter_opt := NONE();
    else
      print(List.toStringCustom(followEquations, Util.id, "[debugFilterEquations] filtering for equations: ") + "\n\n");
      eq_filter_opt := SOME(UnorderedSet.fromList(followEquations, stringHashDjb2, stringEqual));
    end if;

    if Flags.getConfigBool(Flags.DAE_MODE) then
      mainModules := {(DAEMode.main, "DAE-Mode")};
      kind := NBPartition.Kind.DAE;
    else
      mainModules := {};
      kind := NBPartition.Kind.ODE;
    end if;

    // Pre-Partitioning Modules
    // (do not change order SIMPLIFY -> ALIAS -> EVENTS -> DETECTSTATES)
    // (do not change order BINDINGS -> DATA RECONCILIATION -> FUNCTIONALIAS -> ALIAS, data
    // reconciliation needs the binding equations, which the alias modules remove)
    preOptModules := {
      (Bindings.main,      "Bindings"),
      (DataReconciliation.main, "Data Reconciliation"),
      (function FunctionAlias.main(kind = kind, afterInline = false), "FunctionAlias"),
      (function Inline.main(inline_types = inline_types, init = false), "Early Inline"),
      (function FunctionAlias.main(kind = kind, afterInline = true), "FunctionAlias After Inline"),
      (function simplify(init = false), "Simplify"),
      (function Alias.main(kind = kind),  "Alias"),
      (removeStream,       "Remove Stream"),
      (detectAlgorithmLocals, "Algorithm Locals"),
      (DetectStates.main,  "Detect States"),
      (Events.main,        "Events")
    };

    // all main modules are always done in ODE mode
    mainModules := listAppend({
      (function Partitioning.main(kind = NBPartition.Kind.ODE),             "Partitioning"),
      (function Causalize.main(kind = NBPartition.Kind.ODE),                "Causalize"),
      (function Inline.main(inline_types = {DAE.AFTER_INDEX_RED_INLINE()}, init = false), "After Index Reduction Inline"),
      (Initialization.main,                                                 "Initialization")
    }, mainModules);

    // (do not change order SOLVE -> JACOBIAN)
    // (data reconciliation jacobian needs the solved strong components)
    postOptModules := {
      (Evaluation.removeDummies,              "Remove Dummies"),
      (function Tearing.main(kind = kind),    "Tearing"),
      (Partitioning.categorize,               "Categorize"),
      (Solve.main,                            "Solve"),
      (function Jacobian.main(kind = kind),   "Jacobian"),
      (Initialization.minimizeHomotopySystem, "Minimize Homotopy System"),
      (DataReconciliation.createJacobian,     "Data Reconciliation Jacobian")
    };

    (bdae, preOptClocks)  := applyModules(bdae, preOptModules, eq_filter_opt, ClockIndexes.RT_CLOCK_NEW_BACKEND_MODULE);
    (bdae, mainClocks)    := applyModules(bdae, mainModules, eq_filter_opt, ClockIndexes.RT_CLOCK_NEW_BACKEND_MODULE);
    (bdae, postOptClocks) := applyModules(bdae, postOptModules, eq_filter_opt, ClockIndexes.RT_CLOCK_NEW_BACKEND_MODULE);

    if Flags.isSet(Flags.DUMP_BACKEND_CLOCKS) then
      if not listEmpty(preOptClocks) then
        print(StringUtil.headline_4("Pre-Opt Backend Clocks:"));
        print(stringDelimitList(list(Module.moduleClockString(clck) for clck in preOptClocks), "\n") + "\n");
      end if;
      if not listEmpty(mainClocks) then
        print(StringUtil.headline_4("Main Backend Clocks:"));
        print(stringDelimitList(list(Module.moduleClockString(clck) for clck in mainClocks), "\n") + "\n");
      end if;
      if not listEmpty(postOptClocks) then
        print(StringUtil.headline_4("Post-Opt Backend Clocks:"));
        print(stringDelimitList(list(Module.moduleClockString(clck) for clck in postOptClocks), "\n") + "\n\n");
      end if;
    end if;

    backenddaeinfo(bdae);
  end main;

  function applyModules
    input output BackendDAE bdae;
    input list<tuple<Module.wrapper, String>> modules;
    input Option<UnorderedSet<String>> eq_filter_opt;
    input Integer clock_idx;
    output list<tuple<String, Real>> module_clocks = {};
  protected
    Module.wrapper func;
    String name, debugStr = "";
    Real clock_time;
    tuple<Integer, Integer> varSizes, eqnSizes;
  algorithm
    System.reportProgress(-1, 4) "PHASE_BACKEND";
    for module in modules loop
      (func, name) := module;
      System.reportProgressMessage("Compiling model: " + name);
      Error.checkCancel();
      if  Flags.isSet(Flags.FAILTRACE) then
        debugStr := "[failtrace] ........ [" + ClockIndexes.toString(clock_idx) + "] " + name;
        debugStr := debugStr + StringUtil.repeat(".", intMax(60 - stringLength(debugStr), 0));
      end if;
      if clock_idx <> -1 then
        System.realtimeClear(clock_idx);
        System.realtimeTick(clock_idx);
        try
          bdae := func(bdae);
        else
          if Flags.isSet(Flags.FAILTRACE) then
            debugStr := debugStr + " failed\n";
            print(debugStr);
          end if;
          fail();
        end try;
        clock_time := System.realtimeTock(clock_idx);
        ExecStat.execStat("[" + ClockIndexes.toString(clock_idx) + "] " + name);
        module_clocks := (name, clock_time) :: module_clocks;
        if Flags.isSet(Flags.FAILTRACE) then
          (varSizes, eqnSizes) := sizes(bdae);
          debugStr := debugStr + " V(" + intString(Util.tuple21(varSizes)) + "|" + intString(Util.tuple22(varSizes)) +")";
          debugStr := debugStr + " E(" + intString(Util.tuple21(eqnSizes)) + "|" + intString(Util.tuple22(eqnSizes)) +") ";
          if Util.tuple21(varSizes) <> Util.tuple21(eqnSizes) then
            debugStr := debugStr + "XX ";
          end if;
          debugStr := debugStr + StringUtil.repeat(".", intMax(100 - stringLength(debugStr), 0));
          debugStr := debugStr + " " + realString(clock_time) + "s\n";
          print(debugStr);

          // run lowering diagnostics when failtrace is active
          debugLowering(bdae);
        end if;
      else
        bdae := func(bdae);
      end if;

      if Flags.isSet(Flags.OPT_DAE_DUMP) or (Flags.isSet(Flags.BLT_DUMP) and (name == "Causalize" or name == "Solve")) then
        print(toString(bdae, "(" + name + ")"));
      end if;

      if isSome(eq_filter_opt) then
        debugFollowEquations(bdae, eq_filter_opt, "(" + name + ")");
      end if;
    end for;

    module_clocks := listReverse(module_clocks);
  end applyModules;

  function simplify
    "ToDo: add simplification for bindings"
    input output BackendDAE bdae;
    input Boolean init;
  protected
    Pointer<list<Pointer<Variable>>> acc_discrete_states = Pointer.create({});
    Pointer<list<Pointer<Variable>>> acc_previous = Pointer.create({});

    BEquation.MapFuncEqn func = function Equation.simplify(
            name = getInstanceName(),
            indent = "",
            acc_discrete_states = acc_discrete_states,
            acc_previous = acc_previous,
            simplifyExp = function SimplifyExp.simplifyDump(
              includeScope = true,
              name = getInstanceName(),
              indent = ""));
  algorithm
    bdae := match bdae
      local
        EqData eqData;
        VarData varData;

      case MAIN(eqData = eqData as BEquation.EQ_DATA_SIM()) algorithm
        if init then
          eqData.initials := EquationPointers.map(eqData.initials, func);
        else
          eqData.equations := EquationPointers.map(eqData.equations, func);
        end if;
        bdae.eqData := EqData.compress(eqData);

        // update varData with accs obtained from mapping
        bdae.varData := updateDiscreteStates(bdae.varData, acc_discrete_states, acc_previous);
      then bdae;
      else bdae;
    end match;
  end simplify;

  function detectAlgorithmLocals
    "Protected discrete variables that only one algorithm uses (e.g. the buffers of
    Modelica.Blocks.Math.RealFFT) are not part of the system, like the protected
    variables of a function. The algorithm is not solved for them and does not
    depend on them. They keep their storage and their value between invocations
    of the algorithm, which is their pre value (MLS 11.1.2)."
    input output BackendDAE bdae;
  algorithm
    bdae := match bdae
      local
        EqData eqData;
        VarData varData;
        UnorderedMap<ComponentRef, Integer> uses;
        UnorderedSet<ComponentRef> excluded, local_set, eqn_crefs;
        list<ComponentRef> candidates;
        list<Pointer<Variable>> locals;
        Pointer<Variable> var_ptr;
        Equation eqn;

      case MAIN(eqData = eqData as BEquation.EQ_DATA_SIM(), varData = varData as VarData.VAR_DATA_SIM()) algorithm
        uses      := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
        excluded  := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        local_set := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);

        // count the equations that use each variable and exclude variables with a pre value
        for eqn_ptr in EquationPointers.toList(eqData.equations) loop
          eqn := Pointer.access(eqn_ptr);
          eqn_crefs := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
          Equation.map(eqn, function collectCrefsExp(acc = eqn_crefs));
          for cref in UnorderedSet.toList(eqn_crefs) loop
            UnorderedMap.addUpdate(cref, countUse, uses);
          end for;
          Equation.map(eqn, function collectPreCrefs(acc = excluded));
        end for;
        // start values of other variables must not use them
        for v in VariablePointers.toList(varData.variables) loop
          _ := Util.applyOption(BVariable.getStartAttribute(v), function Expression.map(func = function collectCrefsExp(acc = excluded)));
        end for;

        for eqn_ptr in EquationPointers.toList(eqData.equations) loop
          eqn := Pointer.access(eqn_ptr);
          () := match eqn
            case Equation.ALGORITHM() algorithm
              candidates := list(cref for cref guard(isAlgorithmLocalCandidate(cref, uses, excluded)) in eqn.alg.outputs);
              // keep algorithms that would have no output in the system as they are
              if not listEmpty(candidates) and listLength(candidates) < listLength(eqn.alg.outputs) then
                for cref in candidates loop
                  BVariable.setVarKind(BVariable.getVarPointer(cref, sourceInfo()), VariableKind.ALGORITHM_LOCAL());
                  UnorderedSet.add(cref, local_set);
                end for;
                eqn.alg  := Equation.setAlgorithmInputsOutputs(eqn.alg);
                eqn.size := sum(ComponentRef.size(out, true) for out in eqn.alg.outputs);
                Pointer.update(eqn_ptr, eqn);
              end if;
            then ();
            else ();
          end match;
        end for;

        if not UnorderedSet.isEmpty(local_set) then
          locals := list(BVariable.getVarPointer(cref, sourceInfo()) for cref in UnorderedSet.toList(local_set));
          varData.unknowns := VariablePointers.removeList(locals, varData.unknowns);
          varData.initials := VariablePointers.removeList(locals, varData.initials);
          bdae.varData := varData;
        end if;
      then bdae;

      else bdae;
    end match;
  end detectAlgorithmLocals;

  function countUse
    input Option<Integer> old;
    output Integer new = Util.getOptionOrDefault(old, 0) + 1;
  end countUse;

  function isAlgorithmLocalCandidate
    "protected discrete variable of an algorithm that no other equation, pre() or start value uses.
    It has no start equation, so the init xml has to provide its start value."
    input ComponentRef cref;
    input UnorderedMap<ComponentRef, Integer> uses;
    input UnorderedSet<ComponentRef> excluded;
    output Boolean b;
  protected
    Pointer<Variable> var_ptr;
    Option<Expression> start;
  algorithm
    b := UnorderedMap.getOrDefault(cref, uses, 0) == 1 and not UnorderedSet.contains(cref, excluded)
      and InstNode.isVar(ComponentRef.node(cref));
    if b then
      var_ptr := BVariable.getVarPointer(cref, sourceInfo());
      start := BVariable.getStartAttribute(var_ptr);
      b := BVariable.isDiscrete(var_ptr) and Variable.isProtected(Pointer.access(var_ptr))
        and not BVariable.hasPre(var_ptr) and isNone(BVariable.getParent(var_ptr))
        and (isNone(start) or Expression.isLiteralXML(Util.getOption(start)));
    end if;
  end isAlgorithmLocalCandidate;

  function collectPreCrefs
    "collects the crefs used in pre(), previous(), change() and edge()"
    input output Expression exp;
    input UnorderedSet<ComponentRef> acc;
  algorithm
    () := match exp
      case Expression.CALL() guard(Call.isNamed(exp.call, "pre") or Call.isNamed(exp.call, "previous")
                                  or Call.isNamed(exp.call, "change") or Call.isNamed(exp.call, "edge")) algorithm
        Expression.map(exp, function collectCrefsExp(acc = acc));
      then ();
      else ();
    end match;
  end collectPreCrefs;

  function collectCrefsExp
    input output Expression exp;
    input UnorderedSet<ComponentRef> acc;
  algorithm
    () := match exp
      case Expression.CREF() algorithm
        UnorderedSet.add(ComponentRef.stripSubscriptsAll(exp.cref), acc);
      then ();
      else ();
    end match;
  end collectCrefsExp;

  function removeStream
    // TODO this does the same as `simplify`
    // except it calls `SimplifyExp.removeStream`,
    // maybe we can merge those
    input output BackendDAE bdae;
  algorithm
    bdae := match bdae
      local
        EqData eqData;
        Pointer<list<Pointer<Variable>>> acc_discrete_states = Pointer.create({});
        Pointer<list<Pointer<Variable>>> acc_previous = Pointer.create({});

      case MAIN(eqData = eqData as BEquation.EQ_DATA_SIM()) algorithm
        eqData.equations := EquationPointers.map(
          eqData.equations,
          function Equation.simplify(
            name = getInstanceName(),
            indent = "",
            acc_discrete_states = acc_discrete_states,
            acc_previous = acc_previous,
            simplifyExp = SimplifyExp.removeStream));
        bdae.eqData := EqData.compress(eqData);

        // update varData with accs obtained from mapping
        bdae.varData := updateDiscreteStates(bdae.varData, acc_discrete_states, acc_previous);
      then bdae;
      else bdae;
    end match;
  end removeStream;

  function updateDiscreteStates
    "update varData with accs obtained from mapping"
    input output VarData varData;
    input Pointer<list<Pointer<Variable>>> acc_discrete_states;
    input Pointer<list<Pointer<Variable>>> acc_previous;
  algorithm
    varData := match varData
      local
        list<Pointer<Variable>> ads_accessed, ap_accessed;

      case VarData.VAR_DATA_SIM() algorithm
        ads_accessed := Pointer.access(acc_discrete_states);
        ap_accessed  := Pointer.access(acc_previous);

        if not (listEmpty(ads_accessed) and listEmpty(ap_accessed)) then
          VariablePointers.removeList(ads_accessed, varData.unknowns);
          VariablePointers.removeList(ads_accessed, varData.discretes);
          VariablePointers.removeList(ads_accessed, varData.discrete_states);
          VariablePointers.removeList(ads_accessed, varData.initials);

          VariablePointers.removeList(ap_accessed, varData.previous);
          VariablePointers.removeList(ap_accessed, varData.variables);

          VariablePointers.addList(ads_accessed, varData.parameters);
          VariablePointers.addList(ads_accessed, varData.knowns);

          for v in ads_accessed loop
            BVariable.setVarKind(v, VariableKind.PARAMETER(NONE()));
            BVariable.removePartner(v, BackendInfo.setVarPre);
          end for;
        end if;
      then varData;
      else varData;
    end match;
  end updateDiscreteStates;

  function getLoopResiduals
    input BackendDAE bdae;
    output VariablePointers residuals;
  algorithm
    residuals := match bdae
      local
        list<Pointer<Variable>> var_lst = {};

      case MAIN() algorithm
        for syst in bdae.ode loop
          var_lst := listAppend(Partition.getLoopResiduals(syst), var_lst);
        end for;
        for syst in bdae.algebraic loop
          var_lst := listAppend(Partition.getLoopResiduals(syst), var_lst);
        end for;
        for syst in bdae.ode_event loop
          var_lst := listAppend(Partition.getLoopResiduals(syst), var_lst);
        end for;
        for syst in bdae.alg_event loop
          var_lst := listAppend(Partition.getLoopResiduals(syst), var_lst);
        end for;
        for syst in bdae.init loop
          var_lst := listAppend(Partition.getLoopResiduals(syst), var_lst);
        end for;
        residuals := VariablePointers.fromList(var_lst);
      then residuals;

      else VariablePointers.empty();
    end match;
  end getLoopResiduals;

protected
  function lowerVariableData
    "Lowers all variables to backend structure.
    kabdelhak: Splitting up the creation of the variable array and the variable
    pointer arrays in two steps is slightly less effective, but way more readable
    and maintainable."
    input list<Variable> varList;
    output VarData variableData;
  protected
    Variable lowVar;
    list<Variable> vars;
    Pointer<Variable> lowVar_ptr, time_ptr, dummy_ptr;
    list<Pointer<Variable>> unknowns_lst = {}, knowns_lst = {}, initials_lst = {}, auxiliaries_lst = {}, aliasVars_lst = {}, nonTrivialAlias_lst = {};
    list<Pointer<Variable>> states_lst = {}, derivatives_lst = {}, algebraics_lst = {}, discretes_lst = {}, discrete_states_lst = {}, clocked_states_lst = {}, previous_lst = {}, clocks_lst = {};
    list<Pointer<Variable>> inputs_lst = {}, resizables_lst = {}, parameters_lst = {}, constants_lst = {}, records_lst = {}, external_objects_lst = {}, artificials_lst = {};
    VariablePointers variables, unknowns, knowns, initials, auxiliaries, aliasVars, nonTrivialAlias;
    VariablePointers states, derivatives, algebraics, discretes, discrete_states, clocked_states, previous, clocks;
    VariablePointers inputs, resizables, parameters, constants, records, external_objects, artificials;
    UnorderedSet<VariablePointer> binding_iter_set = UnorderedSet.new(BVariable.hash, BVariable.equalName);
    list<Pointer<Variable>> binding_iter_lst;
    Boolean scalarized = Flags.isSet(Flags.NF_SCALARIZE);
    list<Pointer<Variable>> forced_states = {};
  algorithm
    vars := List.flatten(list(Variable.expandChildren(v) for v in varList));

    // instantiate variable data (with one more space for time variable);
    variables := VariablePointers.empty(listLength(vars) + 1, scalarized);

    // create dummy and time var and add then
    // needed to make function BVariable.getVarPointer() more universally applicable
    dummy_ptr := Pointer.create(NBVariable.DUMMY_VARIABLE);
    time_ptr := BVariable.createTimeVar();
    variables := VariablePointers.add(dummy_ptr, variables);
    variables := VariablePointers.add(time_ptr, variables);
    artificials_lst := {dummy_ptr, time_ptr};

    // routine to prepare the lists for pointer arrays
    for var in listReverse(vars) loop
      lowVar_ptr := lowerVariable(var);
      lowVar := Pointer.access(lowVar_ptr);
      variables := VariablePointers.add(lowVar_ptr, variables);
      () := match lowVar.backendinfo.varKind
        local
          Boolean natural;
          Pointer<Variable> der_ptr;
          ComponentRef der_cref;

        // do nothing for size 0 variables, they get removed
        // Note: record elements need to exist in the full
        //   variable array even if they are of size 0
        case _ guard(Variable.size(lowVar) == 0) then ();

        // always consider records known since their attributes are in the unknown section (if they are unknown)
        case VariableKind.RECORD() algorithm
          if Variable.isTopLevelInput(lowVar) then
            inputs_lst := lowVar_ptr :: inputs_lst;
          end if;
          records_lst := lowVar_ptr :: records_lst;
          knowns_lst := lowVar_ptr :: knowns_lst;
        then ();

        case _ guard(Variable.isTopLevelInput(lowVar)) algorithm
          inputs_lst := lowVar_ptr :: inputs_lst;
          knowns_lst := lowVar_ptr :: knowns_lst;
        then ();

        case VariableKind.ALGEBRAIC() algorithm
          algebraics_lst := lowVar_ptr :: algebraics_lst;
          unknowns_lst := lowVar_ptr :: unknowns_lst;
          initials_lst := lowVar_ptr :: initials_lst;
        then ();

        case VariableKind.STATE(natural = natural) algorithm
          if not natural then
            // Check if a frontend $DER variable already exists in variables.
            // If so, reuse it (promote to STATE_DER) to avoid a pointer identity
            // mismatch: equation dep_crefs are lowered to point to the frontend
            // variable, but makeDerVar would create a separate new pointer.
            (der_cref, der_ptr) := BVariable.makeDerVar(BVariable.getVarName(lowVar_ptr));
            if VariablePointers.containsCref(ComponentRef.stripSubscriptsAll(der_cref), variables) then
              der_ptr := VariablePointers.getVarSafe(variables, ComponentRef.stripSubscriptsAll(der_cref), NONE());
              // Promote the existing frontend variable to STATE_DER.
              // It is already in unknowns_lst/initials_lst from its ALGEBRAIC dispatch;
              // it will be filtered out of algebraics_lst after the loop.
              BVariable.setStateDerKind(der_ptr, lowVar_ptr);
            else
              variables := VariablePointers.add(der_ptr, variables);
              unknowns_lst := der_ptr :: unknowns_lst;
              initials_lst := der_ptr :: initials_lst;
            end if;
            BVariable.setStateDerivativeVar(lowVar_ptr, der_ptr);
            derivatives_lst := der_ptr :: derivatives_lst;
            forced_states := lowVar_ptr :: forced_states;
          end if;

          states_lst := lowVar_ptr :: states_lst;
          knowns_lst := lowVar_ptr :: knowns_lst;
          initials_lst := lowVar_ptr :: initials_lst;
        then ();

        case VariableKind.STATE_DER() algorithm
          derivatives_lst := lowVar_ptr :: derivatives_lst;
          unknowns_lst := lowVar_ptr :: unknowns_lst;
          initials_lst := lowVar_ptr :: initials_lst;
        then ();

        case VariableKind.DISCRETE() algorithm
          discretes_lst := lowVar_ptr :: discretes_lst;
          unknowns_lst := lowVar_ptr :: unknowns_lst;
          initials_lst := lowVar_ptr :: initials_lst;
        then ();

        case VariableKind.PREVIOUS() algorithm
          previous_lst := lowVar_ptr :: previous_lst;
          knowns_lst := lowVar_ptr :: knowns_lst;
          initials_lst := lowVar_ptr :: initials_lst;
        then ();

        case VariableKind.PARAMETER() algorithm
          if BVariable.isResizableParameter(lowVar_ptr) then
            resizables_lst := lowVar_ptr :: resizables_lst;
          else
            parameters_lst := lowVar_ptr :: parameters_lst;
          end if;
          knowns_lst := lowVar_ptr :: knowns_lst;
        then ();

        case VariableKind.CONSTANT() algorithm
          constants_lst := lowVar_ptr :: constants_lst;
          knowns_lst := lowVar_ptr :: knowns_lst;
        then ();

        case VariableKind.CLOCK() algorithm
          clocks_lst := lowVar_ptr :: clocks_lst;
        then ();

        // clocked variables are handled just as algebraics or discretes, the clocked type is just for partitioning
        case VariableKind.CLOCKED() algorithm
          if Type.isDiscrete(lowVar.ty) then
            discretes_lst := lowVar_ptr :: discretes_lst;
          else
            algebraics_lst := lowVar_ptr :: algebraics_lst;
          end if;
          unknowns_lst := lowVar_ptr :: unknowns_lst;
          initials_lst := lowVar_ptr :: initials_lst;
        then ();

        case VariableKind.EXTOBJ() algorithm
          // objects without binding are defined by equations in the initialization
          if BVariable.isBound(lowVar_ptr) then
            lowVar_ptr := BVariable.setFixed(lowVar_ptr);
          end if;
          external_objects_lst := lowVar_ptr :: external_objects_lst;
          knowns_lst := lowVar_ptr :: knowns_lst;
        then ();

        /* other cases should not occur up until now */
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + BVariable.toString(var)});
        then fail();

      end match;
    end for;

    // Remove any variables that were promoted from ALGEBRAIC to STATE_DER during
    // the dispatch loop (e.g. frontend $DER.x variables for StateSelect.prefer states).
    algebraics_lst := list(p for p guard(not BVariable.isStateDerivative(p)) in algebraics_lst);

    // create pointer arrays
    unknowns        := VariablePointers.fromList(unknowns_lst, scalarized);
    knowns          := VariablePointers.fromList(knowns_lst, scalarized);
    initials        := VariablePointers.fromList(initials_lst, scalarized);
    auxiliaries     := VariablePointers.fromList(auxiliaries_lst, scalarized);
    aliasVars       := VariablePointers.fromList(aliasVars_lst, scalarized);
    nonTrivialAlias := VariablePointers.fromList(nonTrivialAlias_lst, scalarized);

    states          := VariablePointers.fromList(states_lst, scalarized);
    derivatives     := VariablePointers.fromList(derivatives_lst, scalarized);
    algebraics      := VariablePointers.fromList(algebraics_lst, scalarized);
    discretes       := VariablePointers.fromList(discretes_lst, scalarized);
    discrete_states := VariablePointers.fromList(discrete_states_lst, scalarized);
    clocked_states  := VariablePointers.fromList(clocked_states_lst, scalarized);
    previous        := VariablePointers.fromList(previous_lst, scalarized);
    clocks          := VariablePointers.fromList(clocks_lst, scalarized);

    inputs          := VariablePointers.fromList(inputs_lst, scalarized);
    resizables      := VariablePointers.fromList(resizables_lst, scalarized);
    parameters      := VariablePointers.fromList(parameters_lst, scalarized);
    constants       := VariablePointers.fromList(constants_lst, scalarized);
    records         := VariablePointers.fromList(records_lst, scalarized);
    external_objects:= VariablePointers.fromList(external_objects_lst, scalarized);
    artificials     := VariablePointers.fromList(artificials_lst, scalarized);

    /* lower the variable bindings and add binding iterators */
    variables       := VariablePointers.map(variables, function Variable.mapExp(fn = function Equation.renameCallIterators(prefix = "$i_")));
    variables       := VariablePointers.map(variables, function collectVariableBindingIterators(variables = variables, set = binding_iter_set));
    binding_iter_lst:= UnorderedSet.toList(binding_iter_set);
    variables       := VariablePointers.addList(binding_iter_lst, variables);
    knowns          := VariablePointers.addList(binding_iter_lst, knowns);
    artificials     := VariablePointers.addList(binding_iter_lst, artificials);

    // lower the component references properly
    variables       := VariablePointers.map(variables, function Variable.mapExp(fn = function lowerComponentReferenceExp(variables = variables, complete = true)));
    variables       := VariablePointers.map(variables, function Variable.applyToType(func = function Type.applyToDims(func = function lowerDimension(variables = variables, complete = true))));

    /* lower the records to add children */
    records         := VariablePointers.mapPtr(records, function lowerRecordChildren(variables = variables));

    /* create variable data */
    variableData := BVariable.VAR_DATA_SIM(Pointer.create(0), variables, unknowns, knowns, initials, auxiliaries, aliasVars, nonTrivialAlias,
                      derivatives, algebraics, discretes, discrete_states, clocked_states, previous, clocks,
                      states, inputs, resizables, parameters, constants, records, external_objects, artificials,
                      UnorderedMap.new<BVariable.StateOrder>(ComponentRef.hash, ComponentRef.isEqual), false);

    if Flags.isSet(Flags.DUMP_STATESELECTION_INFO) then
      print(StringUtil.headline_4("[stateselection] (" + intString(listLength(forced_states)) + ") Forced states by StateSelect.ALWAYS:"));
      if listEmpty(forced_states) then
        print("\t<no states>\n\n");
      else
        print(List.toString(forced_states, BVariable.pointerToString, List.Style.NEWLINE_TAB) + "\n\n");
      end if;
    end if;
  end lowerVariableData;

  function lowerVariable
    input Variable var;
    output Pointer<Variable> var_ptr;
  protected
    VariableKind varKind;
    VariableAttributes attributes;
    Annotations annotations;
  algorithm
    try
      attributes := VariableAttributes.create(var.typeAttributes, var.ty, var.attributes, var.children, var.comment);
      annotations := Annotations.create(var.comment, var.attributes, var.name);

      // only change varKind if unset (Iterators are set before)
      var.backendinfo := match var.backendinfo
        case BackendInfo.BACKEND_INFO(varKind = VariableKind.FRONTEND_DUMMY()) algorithm
          (varKind, attributes) := lowerVariableKind(var, attributes, var.ty);
        then BackendInfo.BACKEND_INFO(varKind, attributes, annotations, NONE(), NONE(), NONE(), NONE(), NONE(), NONE());
        else BackendInfo.setAttributes(var.backendinfo, attributes, annotations);
      end match;

      // Remove old type attribute information since it has been converted.
      var.typeAttributes := {};

      // This creates a cyclic dependency, be aware of that!
      (var_ptr, _) := BVariable.makeVarPtr(var, var.name);
    else
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + Variable.toString(var)});
      fail();
    end try;
  end lowerVariable;

  function lowerVariableKind
    "ToDo: Merge this part from old backend conversion:
      /* Consider toplevel inputs as known unless they are protected. Ticket #5591 */
      false := ConnectUtil.topLevelInput(inComponentRef, inVarDirection, inConnectorType, protection);"
    input Variable var;
    output VariableKind varKind;
    input output VariableAttributes attributes;
    input Type ty;
  protected
    Prefixes.Variability min_var, max_var, variability = Variable.variability(var);
    function lowerRecordKind
      input list<Variable> children;
      output Prefixes.Variability min_var = NFPrefixes.Variability.CONTINUOUS;
      output Prefixes.Variability max_var = NFPrefixes.Variability.CONSTANT;
    protected
      Prefixes.Variability tmp_min_var, tmp_max_var;
    algorithm
      for child in children loop
        (tmp_min_var, tmp_max_var) := match child.ty
          case Type.COMPLEX()                           then lowerRecordKind(child.children);
          case Type.ARRAY(elementType = Type.COMPLEX()) then lowerRecordKind(child.children);
          else (Variable.variability(child), Variable.variability(child));
        end match;
        min_var := if tmp_min_var < min_var then tmp_min_var else min_var;
        max_var := if tmp_max_var > max_var then tmp_max_var else max_var;
      end for;
    end lowerRecordKind;
  algorithm
    varKind := match(variability, attributes, ty)
      local
        Type elemTy;
        list<Pointer<Variable>> children = {};

      // clocks and clocked signals
      case (_, _, Type.CLOCK())                                           then VariableKind.CLOCK();
      case (_,_ , _) guard(Binding.isClockOrSampleFunction(var.binding))  then VariableKind.CLOCKED();

      // variable -> artificial state if it has stateSelect = StateSelect.always
      case (NFPrefixes.Variability.CONTINUOUS, VariableAttributes.VAR_ATTR_REAL(stateSelect = SOME(NFBackendExtension.StateSelect.ALWAYS)), _)
        guard(variability == NFPrefixes.Variability.CONTINUOUS)
      then VariableKind.STATE(1, NONE(), false);

      // get external object class
      case (_, _, Type.COMPLEX(complexTy = ComplexType.EXTERNAL_OBJECT()))
      then VariableKind.EXTOBJ(Class.constrainingClassPath(Type.complexNode(ty)));
      case (_, _, Type.ARRAY(elementType = elemTy as Type.COMPLEX(complexTy = ComplexType.EXTERNAL_OBJECT())))
      then VariableKind.EXTOBJ(Class.constrainingClassPath(Type.complexNode(elemTy)));

      // add children pointers for records afterwards, record is considered known if it is of "less" then discrete variability
      case (_, _, Type.COMPLEX()) algorithm
        (min_var, max_var) := lowerRecordKind(var.children);
      then VariableKind.RECORD({}, min_var, max_var);
      case (_, _, Type.ARRAY(elementType = Type.COMPLEX())) algorithm
        (min_var, max_var) := lowerRecordKind(var.children);
      then VariableKind.RECORD({}, min_var, max_var);

      case (NFPrefixes.Variability.CONTINUOUS, _, Type.BOOLEAN())     then VariableKind.DISCRETE();
      case (NFPrefixes.Variability.CONTINUOUS, _, Type.INTEGER())     then VariableKind.DISCRETE();
      case (NFPrefixes.Variability.CONTINUOUS, _, Type.ENUMERATION()) then VariableKind.DISCRETE();
      case (NFPrefixes.Variability.CONTINUOUS, _, _)                  then VariableKind.ALGEBRAIC();

      case (NFPrefixes.Variability.DISCRETE, _, _)                    then VariableKind.DISCRETE();
      case (NFPrefixes.Variability.IMPLICITLY_DISCRETE, _, _)         then VariableKind.DISCRETE();

      case (NFPrefixes.Variability.PARAMETER, _, _)                   then VariableKind.PARAMETER(NONE());
      case (NFPrefixes.Variability.STRUCTURAL_PARAMETER, _, _)        then VariableKind.PARAMETER(NONE()); // CONSTANT ?
      case (NFPrefixes.Variability.NON_STRUCTURAL_PARAMETER, _, _)    then VariableKind.PARAMETER(NONE());
      case (NFPrefixes.Variability.CONSTANT, _, _)                    then VariableKind.CONSTANT();

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;

    // make adjustments to attributes based on variable kind
    attributes := match varKind
      case VariableKind.PARAMETER() then VariableAttributes.setFixed(attributes, ty, true, false);
      else attributes;
    end match;
  end lowerVariableKind;

  function collectVariableBindingIterators
    input output Variable var;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set;
  protected
    Option<Expression> exp_opt;
  algorithm
    BackendInfo.map(var.backendinfo, function collectIterators(variables = variables, set = set));
    exp_opt := Binding.typedExp(var.binding);
    if isSome(exp_opt) then
      Expression.map(Util.getOption(exp_opt), function collectIterators(variables = variables, set = set));
    end if;
  end collectVariableBindingIterators;

  public function lowerRecordChildren
    input Pointer<Variable> var_ptr;
    input VariablePointers variables;
  protected
    Variable var = Pointer.access(var_ptr);
  algorithm
    var := match var
      local
        BackendInfo binfo;
        VariableKind varKind;
      case Variable.VARIABLE(backendinfo = binfo as BackendInfo.BACKEND_INFO(varKind = varKind as VariableKind.RECORD())) algorithm
        varKind.children := list(PointerWeak.downgrade(
          VariablePointers.getVarSafe(variables, ComponentRef.stripSubscriptsAll(child.name), SOME(sourceInfo())))
          for child in var.children);
        // set parent for all children
        varKind.children := list(PointerWeak.downgrade(
          BVariable.setParent(PointerWeak.upgrade(child), var_ptr)) for child in varKind.children);
        binfo.varKind := varKind;
        var.backendinfo := binfo;
      then var;
      else var;
    end match;
    Pointer.update(var_ptr, var);
  end lowerRecordChildren;

  public function lowerUnkownRecordChildren
    input Pointer<Variable> var_ptr;
    input VariablePointers variables;
  algorithm
    if BVariable.isUnknownRecord(var_ptr) then
      lowerRecordChildren(var_ptr, variables);
    end if;
  end lowerUnkownRecordChildren;

  protected function lowerEquationData
    "Lowers all equations to backend structure.
    kabdelhak: Splitting up the creation of the equation array and the equation
    pointer arrays in two steps is slightly less effective, but way more readable
    and maintainable."
    input list<FEquation> eq_lst;
    input list<Algorithm> al_lst;
    input list<FEquation> init_eq_lst;
    input list<Algorithm> init_al_lst;
    output EqData eqData;
    input output VarData varData;
  protected
    UnorderedSet<VariablePointer> set = UnorderedSet.new(BVariable.hash, BVariable.equalName);
    list<Pointer<Equation>> equation_lst, continuous_lst, clocked_lst, discretes_lst, initials_lst, auxiliaries_lst, simulation_lst, removed_lst;
    EquationPointers equations;
    Pointer<Integer> idx = Pointer.create(0);
  algorithm
    equation_lst := lowerEquationsAndAlgorithms(eq_lst, al_lst, init_eq_lst, init_al_lst);
    for eqn_ptr in equation_lst loop
      // uniquely name the equation
      Equation.createName(eqn_ptr, idx, NBEquation.SIMULATION_STR);
      // make all iterators the same and lower them
      Equation.renameIterators(eqn_ptr, "$i");
      lowerEquationIterators(Pointer.access(eqn_ptr), VarData.getVariables(varData), set);
    end for;
    varData   := VarData.addTypedList(varData, UnorderedSet.toList(set), NBVariable.VarData.VarType.ITERATOR);
    equations := EquationPointers.fromList(equation_lst);
    equations := lowerComponentReferences(equations, VarData.getVariables(varData));

    // external objects are known during the simulation, the equations between them are solved in the initialization
    for eqn_ptr in EquationPointers.toList(equations) loop
      if Equation.isExternalObject(eqn_ptr) then
        Pointer.update(eqn_ptr, Equation.setInitial(Pointer.access(eqn_ptr)));
      end if;
    end for;

    (simulation_lst, continuous_lst, clocked_lst, discretes_lst, initials_lst, auxiliaries_lst, removed_lst) := BEquation.typeList(EquationPointers.toList(equations));

    equations := EquationPointers.removeList(clocked_lst, equations);
    (equations, varData) := Resizable.resize(equations, varData);

    eqData := BEquation.EQ_DATA_SIM(
      uniqueIndex = idx,
      equations   = equations,
      simulation  = EquationPointers.fromList(simulation_lst),
      continuous  = EquationPointers.fromList(continuous_lst),
      clocked     = EquationPointers.fromList(clocked_lst),
      discretes   = EquationPointers.fromList(discretes_lst),
      initials    = EquationPointers.fromList(initials_lst),
      auxiliaries = EquationPointers.fromList(auxiliaries_lst),
      removed     = EquationPointers.fromList(removed_lst)
    );

  end lowerEquationData;

  function lowerEquationsAndAlgorithms
    "ToDo! Replace instNode in all Crefs
    Converts all frontend equations and algorithms to backend equations."
    input list<FEquation> eq_lst;
    input list<Algorithm> al_lst;
    input list<FEquation> init_eq_lst;
    input list<Algorithm> init_al_lst;
    output list<Pointer<Equation>> equations = {};
  algorithm
    // ---------------------------
    // convert all equations
    // ---------------------------
    for eq in eq_lst loop
      // returns a list of equations since for and if equations might be split up
      equations := listAppend(lowerEquation(eq, false), equations);
    end for;

    // ---------------------------
    // convert all algorithms
    // ---------------------------
    for alg in al_lst loop
      equations := lowerAlgorithm(alg, false) :: equations;
    end for;

    // ---------------------------
    // convert all initial equations
    // ---------------------------
    for eq in init_eq_lst loop
      // returns a list of equations since for and if equations might be split up
      equations := listAppend(lowerEquation(eq, true), equations);
    end for;

    // ---------------------------
    // convert all initial algorithms
    // ---------------------------
    for alg in init_al_lst loop
      equations := lowerAlgorithm(alg, true) :: equations;
    end for;
  end lowerEquationsAndAlgorithms;

  function lowerEquation
    input FEquation frontend_equation                 "Original Frontend equation.";
    input Boolean init                                "True if an initial equation should be created.";
    input Boolean in_for = false;
    output list<Pointer<Equation>> backend_equations  "Resulting Backend equations.";
  algorithm
    backend_equations := match frontend_equation
      local
        Expression lhs, rhs;
        Type ty;
        DAE.ElementSource source;
        EquationAttributes attr;
        Statement stmt;
        Algorithm alg;

      case FEquation.EQUALITY(lhs = lhs, rhs = rhs, ty = ty, source = source) algorithm
        attr := lowerEquationAttributes(ty, init);
        backend_equations := match ty
          case Type.ARRAY()   then {Pointer.create(BEquation.ARRAY_EQUATION(ty, lhs, rhs, source, attr, Type.complexSize(ty)))};
          case Type.COMPLEX() then {Pointer.create(BEquation.RECORD_EQUATION(ty, lhs, rhs, source, attr, Type.recordFieldCount(ty)))};
          case Type.TUPLE()   then {Pointer.create(BEquation.RECORD_EQUATION(ty, lhs, rhs, source, attr, Type.tupleFieldCount(ty)))};
                              else {Pointer.create(BEquation.SCALAR_EQUATION(ty, lhs, rhs, source, attr))};
        end match;
      then backend_equations;

      case FEquation.FOR()    then lowerForEquation(frontend_equation, init);
      case FEquation.IF()     then lowerIfEquation(frontend_equation, init, in_for);
      case FEquation.WHEN()   then lowerWhenEquation(frontend_equation, init);
      case FEquation.ASSERT() then lowerAssert(frontend_equation, init);

      // wrap no return call in algorithm
      case FEquation.NORETCALL() algorithm
        stmt := Statement.NORETCALL(frontend_equation.exp, frontend_equation.source);
        alg  := Algorithm.ALGORITHM({stmt}, {}, {}, NONE(), NFInstNode.NO_SCOPE, frontend_equation.source);
        alg  := Algorithm.setInputsOutputs(alg);
      then {lowerAlgorithm(alg, init)};

      // These have to be called inside a when equation body since they need
      // to get passed a condition from surrounding when equation.
      case FEquation.TERMINATE() algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for TERMINATE expression without condition:\n" + FEquation.toString(frontend_equation)});
      then fail();
      case FEquation.REINIT() algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for REINIT expression without condition:\n" + FEquation.toString(frontend_equation)});
      then fail();

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + FEquation.toString(frontend_equation)});
      then fail();
    end match;
  end lowerEquation;

  function lowerForEquation
    input FEquation frontend_equation;
    input Boolean init;
    output list<Pointer<Equation>> backend_equations = {};
  protected
    Expression range;
    list<Pointer<Equation>> new_body = {};
    Equation body_elem;
    list<FEquation> body;
    list<IfEquationBody> bodies;
    ComponentRef iterator;
    Boolean isAlgorithm;
    Algorithm alg;
    Integer size;
  algorithm
    backend_equations := match frontend_equation
       case FEquation.FOR(range = SOME(range)) algorithm
        if not Expression.emptyRange(range) then
          // Treat each body equation individually because they can have different equation attributes
          // E.g.: DISCRETE, EvalStages
          iterator := ComponentRef.fromNode(frontend_equation.iterator, Type.INTEGER(), {}, NFComponentRef.Origin.ITERATOR);
          for eq in frontend_equation.body loop
            for body_elem_ptr in lowerEquation(eq, init, true) loop
              body_elem := Pointer.access(body_elem_ptr);
              new_body := match body_elem
                case Equation.IF_EQUATION() algorithm
                  bodies := IfEquationBody.split(body_elem.body);
                  for body in bodies loop
                    new_body := Pointer.create(BEquation.IF_EQUATION(IfEquationBody.size(body), body, body_elem.source, body_elem.attr)) :: new_body;
                  end for;
                then new_body;
                else body_elem_ptr :: new_body;
              end match;
            end for;
          end for;
          for body_elem_ptr in new_body loop
            body_elem   := Pointer.access(body_elem_ptr);
            isAlgorithm := Equation.isAlgorithm(body_elem_ptr);
            body_elem   := BEquation.FOR_EQUATION(
              size    = Expression.rangeSize(range) * Equation.size(body_elem_ptr),
              iter    = Iterator.SINGLE(iterator, range, NONE()),
              body    = {body_elem},
              source  = frontend_equation.source,
              attr    = Equation.getAttributes(body_elem)
            );

            // merge iterators of each for equation instead of having nested loops (for {i in 1:10, j in 1:3, k in 1:5})
            body_elem := Equation.mergeIterators(body_elem);
            // inline if size 1
            body_elem := Equation.simplify(body_elem);

            // if the body was an algorithm (asserts) merge it back to an algorithm
            if isAlgorithm then
              alg       := Algorithm.ALGORITHM(Equation.toStatement(body_elem), {}, {}, NONE(), NFInstNode.NO_SCOPE, frontend_equation.source);
              alg       := Algorithm.setInputsOutputs(alg);
              size      := sum(ComponentRef.size(out, true) for out in alg.outputs);
              body_elem := Equation.ALGORITHM(size, alg, alg.source, DAE.EXPAND(), Equation.getAttributes(body_elem));
            end if;

            Pointer.update(body_elem_ptr, body_elem);
            backend_equations := body_elem_ptr :: backend_equations;
          end for;
        else
          if Flags.isSet(Flags.FAILTRACE) then
            Error.addMessage(Error.COMPILER_WARNING,{getInstanceName()
              + ": Empty for-equation got removed:\n" + FEquation.toString(frontend_equation)});
          end if;
        end if;
      then backend_equations;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + FEquation.toString(frontend_equation)});
      then fail();
    end match;
  end lowerForEquation;

  function lowerIfEquation
    input FEquation frontend_equation;
    input Boolean init;
    input Boolean in_for;
    output list<Pointer<Equation>> backend_equations;
  algorithm
    backend_equations := match frontend_equation
      local
        list<FEquation.Branch> branches;
        DAE.ElementSource source;
        IfEquationBody ifEqBody;
        list<IfEquationBody> bodies;

      case FEquation.IF(branches = branches, source = source) algorithm
        try
          ifEqBody  := lowerIfEquationBody(branches, init, in_for or FEquation.sizeOf(frontend_equation) == 0);
        else
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + FEquation.toString(frontend_equation)});
          fail();
        end try;

        if Expression.isEnd(ifEqBody.condition) then
          // if the condition is end from the start, there is no alternatives.
          // remove surrounding if structure and return body equations
          backend_equations := ifEqBody.then_eqns;
        else
          // split up the if equations to parse them indvidually
          bodies  := IfEquationBody.split(ifEqBody);
          backend_equations := list(IfEquationBody.toEquation(body, source, init) for body in bodies);
        end if;
      then backend_equations;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + FEquation.toString(frontend_equation)});
      then fail();

    end match;
  end lowerIfEquation;

  function lowerIfEquationBody
    input list<FEquation.Branch> branches;
    input Boolean init;
    input Boolean allow_imbalance;
    output IfEquationBody ifEq;
  algorithm
    ifEq := match branches
      local
        FEquation.Branch branch;
        list<FEquation.Branch> rest;
        list<Pointer<Equation>> eqns;
        Expression condition;
        IfEquationBody result;

      // lower current branch
      case branch::rest
        algorithm
          (eqns, condition) := lowerIfBranch(branch, init);
          if Expression.isTrue(condition) then
            // finish recursion when a condition is found to be true because
            // following branches can never be reached. Also the last plain else
            // case has default Boolean true value in the NF.
            result := BEquation.IF_EQUATION_BODY(Expression.END(), eqns, NONE());
          elseif Expression.isFalse(condition) then
            // discard a branch and continue with the rest if a condition is
            // found to be false, because it can never be reached.
            result := lowerIfEquationBody(rest, init, allow_imbalance);
          else
            if listEmpty(rest) and (init or allow_imbalance) then
              result := BEquation.IF_EQUATION_BODY(condition, eqns, NONE());
            else
              result := BEquation.IF_EQUATION_BODY(condition, eqns, SOME(lowerIfEquationBody(rest, init, allow_imbalance)));
            end if;
          end if;
      then result;

      // We should never get an empty list here since the last condition has to
      // be TRUE. If-Equations have to have a plain else case for consistency!
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed due to invalid missing else case."});
      then fail();
    end match;
  end lowerIfEquationBody;

  function lowerIfBranch
    input FEquation.Branch branch;
    input Boolean init;
    output list<Pointer<Equation>> eqns;
    output Expression cond;
  algorithm
    (eqns, cond) := match branch
      case FEquation.BRANCH() algorithm
        if Expression.isFalse(branch.condition) then
          // Save some time by not lowering body if condition is false.
          eqns := {};
        else
          eqns := lowerIfBranchBody(branch.body, init);
        end if;
      then (eqns, branch.condition);

      case FEquation.INVALID_BRANCH() algorithm
        // what to do with error message from invalid branch? Is that even needed?
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for invalid branch that should not exist outside of frontend."});
      then fail();

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed without proper error message."});
      then fail();

    end match;
  end lowerIfBranch;

  function lowerIfBranchBody
    input list<FEquation.Equation> body;
    input Boolean init;
    input output list<Pointer<Equation>> eqns = {};
  algorithm
    eqns := match body
      local
        FEquation.Equation elem;
        list<FEquation.Equation> rest;
      case {}         then eqns;
      case elem::rest then lowerIfBranchBody(rest, init, listAppend(lowerEquation(elem, init), eqns));
    end match;
  end lowerIfBranchBody;

  function lowerAssert
    input FEquation frontend_eq;
    input Boolean init;
    output list<Pointer<Equation>> backend_equations;
  algorithm
    backend_equations := match frontend_eq
      local
        Algorithm alg;
        Expression cond;

      case FEquation.ASSERT() algorithm
        EquationAttributes.default(EquationKind.EMPTY, init);
        cond := if Expression.isCall(frontend_eq.condition) then frontend_eq.condition else Expression.CALL(Call.makeTypedCall(
          fn          = NFBuiltinFuncs.NO_EVENT,
          args        = {frontend_eq.condition},
          variability = Expression.variability(frontend_eq.condition),
          purity      = NFPrefixes.Purity.PURE));
        alg := Algorithm.ALGORITHM({Statement.ASSERT(cond, frontend_eq.message, frontend_eq.level, frontend_eq.source)},
          {}, {}, NONE(), frontend_eq.scope, frontend_eq.source);
      then {lowerAlgorithm(alg, init)};

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + FEquation.toString(frontend_eq)});
      then fail();
    end match;
  end lowerAssert;

  function lowerWhenEquation
    input FEquation frontend_eq;
    input Boolean init;
    output list<Pointer<Equation>> backend_equations;
  algorithm
    backend_equations := match frontend_eq
      local
        BEquation.WhenEquationBody whenEqBody;
        list<BEquation.WhenEquationBody> bodies;
        list<Pointer<Equation>> eqs;

      case FEquation.WHEN() algorithm
        // When equation inside initial actually not allowed. Throw error?
        SOME(whenEqBody) := lowerWhenEquationBody(frontend_eq.branches);
        bodies := BEquation.WhenEquationBody.split(whenEqBody);
        eqs := list(Pointer.create(BEquation.WHEN_EQUATION(
          size    = BEquation.WhenEquationBody.size(b),
          body    = b,
          source  = frontend_eq.source,
          attr    = EquationAttributes.default(if BEquation.WhenEquationBody.size(b) > 0 then EquationKind.DISCRETE else EquationKind.EMPTY, init)
        )) for b in bodies);
      then listAppend(eqs, lowerWhenIfStatements(frontend_eq, init));

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + FEquation.toString(frontend_eq)});
      then fail();

    end match;
  end lowerWhenEquation;

  function lowerWhenIfStatements
    "Function calls, asserts, terminate and reinit inside if- and for-equations of a when
     equation cannot be expressed as when-assignments like the assignments in
     the same branches (lowerWhenBranchIf), so they are collected into a
     when-algorithm with the same conditions instead."
    input FEquation whenEq;
    input Boolean init;
    output list<Pointer<Equation>> algs = {};
  protected
    list<tuple<Expression, list<Statement>>> branches = {};
    list<Statement> stmts;
    Algorithm alg;
  algorithm
    () := match whenEq
      case FEquation.WHEN() algorithm
        for branch in whenEq.branches loop
          () := match branch
            case FEquation.BRANCH() algorithm
              stmts := List.flatten(list(lowerIfEquationStatements(eq) for eq in branch.body));
              branches := (branch.condition, stmts) :: branches;
            then ();
            else ();
          end match;
        end for;
        if not Statement.branchesEmpty(branches) then
          alg := Algorithm.ALGORITHM({Statement.WHEN(listReverse(branches), whenEq.source)}, {}, {}, NONE(), NFInstNode.NO_SCOPE, whenEq.source);
          alg := Algorithm.setInputsOutputs(alg);
          algs := {lowerAlgorithm(alg, init)};
        end if;
      then ();
      else ();
    end match;
  end lowerWhenIfStatements;

  function lowerIfEquationStatements
    "The if-statement with the function calls, asserts, terminate and reinit of
     the branches of an if-equation or the for-statement with those of a for-equation,
     nothing for other equations. Empty branches are kept so the else branches stay exclusive."
    input FEquation eq;
    output list<Statement> stmts = {};
  protected
    list<tuple<Expression, list<Statement>>> branches = {};
    list<Statement> body;
  algorithm
    () := match eq
      case FEquation.IF() algorithm
        for branch in eq.branches loop
          () := match branch
            case FEquation.BRANCH() algorithm
              body := List.flatten(list(lowerWhenIfStatement(e) for e in branch.body));
              branches := (branch.condition, body) :: branches;
            then ();
            else ();
          end match;
        end for;
        if not Statement.branchesEmpty(branches) then
          stmts := {Statement.IF(listReverse(branches), eq.source)};
        end if;
      then ();

      case FEquation.FOR() algorithm
        body := List.flatten(list(lowerWhenIfStatement(e) for e in eq.body));
        if not listEmpty(body) then
          stmts := {Statement.FOR(eq.iterator, eq.range, body, Statement.ForType.NORMAL(), eq.source, {})};
        end if;
      then ();
      else ();
    end match;
  end lowerIfEquationStatements;

  function lowerWhenIfStatement
    input FEquation eq;
    output list<Statement> stmts;
  algorithm
    stmts := match eq
      case FEquation.NORETCALL() then {Statement.NORETCALL(eq.exp, eq.source)};
      case FEquation.ASSERT()    then {Statement.ASSERT(eq.condition, eq.message, eq.level, eq.source)};
      case FEquation.TERMINATE() then {Statement.TERMINATE(eq.message, eq.source)};
      case FEquation.REINIT()    then {Statement.REINIT(eq.cref, eq.reinitExp, eq.source)};
      case FEquation.IF()        then lowerIfEquationStatements(eq);
      case FEquation.FOR()       then lowerIfEquationStatements(eq);
      else {};
    end match;
  end lowerWhenIfStatement;

  function lowerWhenEquationBody
    input list<FEquation.Branch> branches;
    output Option<BEquation.WhenEquationBody> whenEq;
  algorithm
    whenEq := match branches
      local
        FEquation.Branch branch;
        list<FEquation.Branch> rest;
        list<BEquation.WhenStatement> stmts;
        Expression condition;

      // End of the line
      case {} then NONE();

      // lower current branch
      case branch::rest
        algorithm
          (stmts, condition) := lowerWhenBranch(branch);
      then SOME(BEquation.WHEN_EQUATION_BODY(condition, stmts, lowerWhenEquationBody(rest)));

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();

    end match;
  end lowerWhenEquationBody;

  function lowerWhenBranch
    input FEquation.Branch branch;
    output list<BEquation.WhenStatement> stmts;
    output Expression cond;
  algorithm
    (stmts, cond) := match branch
      local
        Expression condition;
        list<FEquation.Equation> body;
      case FEquation.BRANCH(condition = condition, body = body)
        // ToDo! Use condition variability here to have proper type of the
        // auxiliary that will be created for the condition.
      then (lowerWhenBranchBody(condition, body), condition);

      case FEquation.INVALID_BRANCH() algorithm
        // what to do with error message from invalid branch? Is that even needed?
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for invalid branch that should not exist outside of frontend."});
      then fail();

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed without proper error message."});
      then fail();

    end match;
  end lowerWhenBranch;

  function lowerWhenBranchBody
    input Expression condition;
    input list<FEquation.Equation> body;
    input output list<BEquation.WhenStatement> stmts = {};
  algorithm
    stmts := match body
      local
        FEquation.Equation elem;
        list<FEquation.Equation> rest;
      case elem::rest then lowerWhenBranchBody(condition, rest, lowerWhenBranchStatement(elem, condition, stmts));
      else listReverse(stmts);
    end match;
  end lowerWhenBranchBody;

  function lowerWhenBranchStatement
    input FEquation.Equation eq;
    input Expression condition;
    input output list<BEquation.WhenStatement> stmts;
  algorithm
    stmts := match eq
      local
        ComponentRef cref;
        Expression rhs;

      case FEquation.TERMINATE()                                  then BEquation.TERMINATE(eq.message, eq.source) :: stmts;
      case FEquation.REINIT(cref = Expression.CREF(cref = cref))  then BEquation.REINIT(cref, eq.reinitExp, eq.source) :: stmts;
      case FEquation.NORETCALL()                                  then BEquation.NORETCALL(eq.exp, eq.source) :: stmts;
      case FEquation.ASSERT()                                     then BEquation.ASSERT(eq.condition, eq.message, eq.level, eq.source) :: stmts;
      case FEquation.EQUALITY()                                   then BEquation.ASSIGN(eq.lhs, eq.rhs, eq.source) :: stmts;
      case FEquation.IF() algorithm
        for tpl in lowerWhenIf(eq.branches) loop
          (cref, rhs) := tpl;
          stmts := BEquation.ASSIGN(Expression.fromCref(cref), rhs, eq.source) :: stmts;
        end for;
      then stmts;

      // collected into a when-algorithm by lowerWhenIfStatements
      // ToDo: assignments inside of for-equations
      case FEquation.FOR() guard(List.all(eq.body, isWhenEffect))  then stmts;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + FEquation.toString(eq)});
      then fail();
    end match;
  end lowerWhenBranchStatement;

  function isWhenEffect
    "true for equations of a when-equation that only have side effects"
    input FEquation.Equation eq;
    output Boolean b;
  algorithm
    b := match eq
      case FEquation.NORETCALL()  then true;
      case FEquation.ASSERT()     then true;
      case FEquation.TERMINATE()  then true;
      case FEquation.FOR()        then List.all(eq.body, isWhenEffect);
      else false;
    end match;
  end isWhenEffect;

  function lowerWhenIf
    "inlines IF-equations to IF-expressions in WHEN-equations"
    input list<FEquation.Branch> branches;
    output list<tuple<ComponentRef, Expression>> assignments;
  protected
    list<list<tuple<ComponentRef, Expression>>> branch_assignments;
    list<tuple<ComponentRef, Expression>> head;
    list<Expression> conditions;
    UnorderedMap<ComponentRef, Expression> if_map = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    ComponentRef cref;
    Expression rhs, condition;
  algorithm
    // traverse in reverse to create innermost first, the last branch has to be the else branch.
    // with parameter conditions the else branch can be left out, then one of the branches is taken.
    branch_assignments := list(lowerWhenIfBranch(branch) for branch in listReverse(branches));
    if List.all(branch_assignments, listEmpty) then
      assignments := {};
      return;
    end if;
    condition :: conditions := list(lowerWhenIfCondition(branch) for branch in listReverse(branches));
    if not (Expression.isTrue(condition) or List.all(branches, isParameterBranch)) then
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because an if-equation inside a when-equation has no else branch."});
      fail();
    end if;

    // e.g. slices in one branch and the whole array in another one
    if not List.all(branch_assignments, function sameAssignedCrefs(other = listHead(branch_assignments))) then
      branch_assignments := splitWholeAssignments(branch_assignments);
    end if;

    head :: branch_assignments := branch_assignments;
    for tpl in head loop
      (cref, rhs) := tpl;
      if UnorderedMap.contains(cref, if_map) then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because a branch has multiple assignments for " + ComponentRef.toString(cref) + "."});
        fail();
      end if;
      UnorderedMap.add(cref, rhs, if_map);
    end for;

    for a in branch_assignments loop
      condition :: conditions := conditions;
      if not sameAssignedCrefs(a, head) then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the branches assign different variables:\n"
          + assignedCrefsString(head) + "\n" + assignedCrefsString(a)});
        fail();
      end if;
      for tpl in a loop
        (cref, rhs) := tpl;
        UnorderedMap.add(cref, Expression.IF(Expression.typeOf(rhs), condition, rhs, UnorderedMap.getSafe(cref, if_map, sourceInfo())), if_map);
      end for;
    end for;

    assignments := UnorderedMap.toList(if_map);
  end lowerWhenIf;

  function isParameterBranch
    input FEquation.Branch branch;
    output Boolean res;
  algorithm
    res := match branch
      case FEquation.BRANCH() then branch.conditionVar <= NFPrefixes.Variability.PARAMETER;
      else false;
    end match;
  end isParameterBranch;

  function lowerWhenIfCondition
    input FEquation.Branch branch;
    output Expression condition;
  algorithm
    condition := match branch
      case FEquation.BRANCH() then branch.condition;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + FEquation.Branch.toString(branch, "")});
      then fail();
    end match;
  end lowerWhenIfCondition;

  function lowerWhenIfBranch
    "the assignments of an if-equation branch in a when-equation, nested if-equations are inlined"
    input FEquation.Branch branch;
    output list<tuple<ComponentRef, Expression>> assignments = {};
  algorithm
    () := match branch
      local
        ComponentRef cref;

      case FEquation.BRANCH() algorithm
        for eq in branch.body loop
          assignments := match eq
            case FEquation.EQUALITY(lhs = Expression.CREF(cref = cref)) then (cref, eq.rhs) :: assignments;
            case FEquation.IF() then listAppend(listReverse(lowerWhenIf(eq.branches)), assignments);

            // collected into a when-algorithm by lowerWhenIfStatements
            case FEquation.NORETCALL() then assignments;
            case FEquation.ASSERT()    then assignments;
            case FEquation.TERMINATE() then assignments;
            case FEquation.REINIT()    then assignments;

            else algorithm
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for branch equation:\n" + FEquation.toString(eq)});
            then fail();
          end match;
        end for;
        assignments := listReverse(assignments);
      then ();

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + FEquation.Branch.toString(branch, "")});
      then fail();
    end match;
  end lowerWhenIfBranch;

  function assignedCrefsString
    input list<tuple<ComponentRef, Expression>> assignments;
    output String str = stringDelimitList(list(ComponentRef.toString(Util.tuple21(tpl)) for tpl in assignments), ", ");
  end assignedCrefsString;

  function sameAssignedCrefs
    input list<tuple<ComponentRef, Expression>> assignments;
    input list<tuple<ComponentRef, Expression>> other;
    output Boolean b;
  algorithm
    b := listLength(assignments) == listLength(other) and
      List.all(assignments, function isAssignedCref(assignments = other)) and
      List.all(other, function isAssignedCref(assignments = assignments));
  end sameAssignedCrefs;

  function isAssignedCref
    input tuple<ComponentRef, Expression> tpl;
    input list<tuple<ComponentRef, Expression>> assignments;
    output Boolean b = List.any(assignments, function isAssignmentOf(cref = Util.tuple21(tpl)));
  end isAssignedCref;

  function isAssignmentOf
    input tuple<ComponentRef, Expression> tpl;
    input ComponentRef cref;
    output Boolean b = ComponentRef.isEqual(Util.tuple21(tpl), cref);
  end isAssignmentOf;

  function splitWholeAssignments
    "splits assignments of a whole array into the slices other branches assign,
    e.g. g = pre(g) into g[{1,2}] = pre(g)[{1,2}] and g[{3,4}] = pre(g)[{3,4}]"
    input list<list<tuple<ComponentRef, Expression>>> branch_assignments;
    output list<list<tuple<ComponentRef, Expression>>> result = {};
  protected
    list<ComponentRef> slices = {};
    list<ComponentRef> cref_slices;
    list<tuple<ComponentRef, Expression>> assignments;
    ComponentRef cref;
    Expression rhs;
  algorithm
    // slices of the last part of a cref
    for a in branch_assignments loop
      for tpl in a loop
        cref := Util.tuple21(tpl);
        if ComponentRef.hasSubscripts(cref) and not ComponentRef.hasSubscripts(ComponentRef.rest(cref))
          and not List.isMemberOnTrue(cref, slices, ComponentRef.isEqual) then
          slices := cref :: slices;
        end if;
      end for;
    end for;

    for a in branch_assignments loop
      assignments := {};
      for tpl in a loop
        (cref, rhs) := tpl;
        cref_slices := if ComponentRef.hasSubscripts(cref) then {} else
          list(c for c guard(ComponentRef.isEqualStrip(c, cref)) in slices);
        if not listEmpty(cref_slices) and Type.sizeOf(ComponentRef.getSubscriptedType(cref))
            == sum(Type.sizeOf(ComponentRef.getSubscriptedType(c)) for c in cref_slices) then
          for c in cref_slices loop
            assignments := (c, SimplifyExp.simplify(Expression.applySubscripts(ComponentRef.getSubscripts(c), rhs))) :: assignments;
          end for;
        else
          assignments := tpl :: assignments;
        end if;
      end for;
      result := listReverse(assignments) :: result;
    end for;
    result := listReverse(result);
  end splitWholeAssignments;

  public function lowerAlgorithm
    input Algorithm alg;
    input Boolean init;
    output Pointer<Equation> eq;
  protected
    Integer size;
    list<ComponentRef> outputs;
    EquationAttributes attr;
  algorithm
    size := sum(ComponentRef.size(out, true) for out in alg.outputs);

    if listEmpty(alg.outputs) then
      attr := EquationAttributes.default(EquationKind.EMPTY, init);
    elseif Algorithm.isDiscrete(alg) then
      attr := EquationAttributes.default(EquationKind.DISCRETE, init);
    else
      attr := EquationAttributes.default(EquationKind.CONTINUOUS, init);
    end if;
    eq := Pointer.create(Equation.ALGORITHM(size, alg, alg.source, DAE.EXPAND(), attr));
  end lowerAlgorithm;

  function lowerEquationAttributes
    input Type ty;
    input Boolean init;
    output EquationAttributes attr;
  algorithm
    if Type.isClock(ty) then
      attr := EquationAttributes.default(EquationKind.CLOCKED, init, SOME(-1));
    elseif Type.isDiscrete(ty) then
      attr := EquationAttributes.default(EquationKind.DISCRETE, init);
    else
      attr := EquationAttributes.default(EquationKind.CONTINUOUS, init);
    end if;
  end lowerEquationAttributes;

  protected function lowerComponentReferences
    input output EquationPointers equations;
    input VariablePointers variables;
  algorithm
    equations := EquationPointers.mapExp(equations, function lowerComponentReferenceExp(variables = variables, complete = true),
      SOME(function lowerComponentReference(variables = variables, complete = true)));
  end lowerComponentReferences;

  public function lowerComponentReferenceExp
    input output Expression exp;
    input VariablePointers variables;
    input Boolean complete = true       "if false it will not report lowering errors";
  algorithm
    exp := match exp
      local
        Call call;

      case Expression.CREF() guard(not ComponentRef.isNameNode(exp.cref))
      then Expression.CREF(exp.ty, lowerComponentReference(exp.cref, variables, complete));

      case Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR()) algorithm
        call.iters := list(Util.applyTuple21(tpl, function lowerInstNode(variables = variables, complete = complete)) for tpl in call.iters);
        exp.call := call;
      then exp;

      case Expression.CALL(call = call as Call.TYPED_REDUCTION()) algorithm
        call.iters := list(Util.applyTuple21(tpl, function lowerInstNode(variables = variables, complete = complete)) for tpl in call.iters);
        exp.call := call;
      then exp;

      case Expression.LET() algorithm
        exp.node := lowerInstNode(exp.node, variables, complete);
      then exp;

      else exp;
    end match;

    // also lower dimensions in the case of resizable variables
    exp := Expression.applyToType(exp, function Type.applyToDims(func = function lowerDimension(variables = variables, complete = complete)));
  end lowerComponentReferenceExp;

  public function lowerComponentReference
    input output ComponentRef cref;
    input VariablePointers variables;
    input Boolean complete = true       "if false it will not report lowering errors";
  protected
    Pointer<Variable> var;
  algorithm
    try
      if not ComponentRef.isWild(cref) then
        var  := VariablePointers.getVarSafe(variables, ComponentRef.stripSubscriptsAll(cref), if complete then SOME(sourceInfo()) else NONE());
        cref := lowerComponentReferenceInstNode(cref, var);
        cref := ComponentRef.mapSubscripts(cref, function Subscript.mapExp(func = function lowerComponentReferenceExp(variables = variables, complete = complete)));
      end if;
    else
      if Flags.isSet(Flags.FAILTRACE) and complete then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + ComponentRef.toString(cref)});
      end if;
    end try;
  end lowerComponentReference;

  protected function lowerDimension
    input output Dimension dim;
    input VariablePointers variables;
    input Boolean complete;
  algorithm
    dim := match dim
      case Dimension.RESIZABLE() algorithm
        dim.exp := Expression.map(dim.exp, function lowerComponentReferenceExp(variables = variables, complete = complete));
      then dim;

      else dim;
    end match;
  end lowerDimension;

  function collectIterators
    "collects all iterators in expressions and creates variables for them.
    in bindings they are only known locally but they still need a respective variable"
    input output Expression exp;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set;
  algorithm
    try
    () := match exp
      local
        Call call;

      case Expression.CREF() guard(not (VariablePointers.containsCref(ComponentRef.stripSubscriptsAll(exp.cref), variables)
        or ComponentRef.isNameNode(exp.cref) or ComponentRef.isWild(exp.cref))) algorithm
        UnorderedSet.add(lowerIterator(exp.cref), set);
      then ();

      case Expression.CALL(call = call as Call.TYPED_ARRAY_CONSTRUCTOR()) algorithm
        for tpl in call.iters loop
          collectIterator(Util.tuple21(tpl), variables, set);
        end for;
      then ();

      case Expression.CALL(call = call as Call.TYPED_REDUCTION()) algorithm
        for tpl in call.iters loop
          collectIterator(Util.tuple21(tpl), variables, set);
        end for;
      then ();
      else ();
    end match;
    else
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for " + Expression.toString(exp)});
      fail();
    end try;
  end collectIterators;

  function collectIterator
    "collects all iterators in bindings and creates variables for them.
    in bindings they are only known locally but they still need a respective variable"
    input InstNode iterator;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set;
  protected
    ComponentRef cref;
  algorithm
    cref := ComponentRef.fromNode(iterator, InstNode.getType(iterator), {}, NFComponentRef.Origin.ITERATOR);
    cref := ComponentRef.stripSubscriptsAll(cref);
    if not VariablePointers.containsCref(cref, variables) then
      UnorderedSet.add(lowerIterator(cref), set);
    end if;
  end collectIterator;

  function lowerInstNode
    input output InstNode node;
    input VariablePointers variables;
    input Boolean complete = true;
  protected
    ComponentRef cref = ComponentRef.fromNode(node, Type.INTEGER(), {}, NFComponentRef.Origin.ITERATOR);
    Pointer<Variable> var;
  algorithm
    try
      var := VariablePointers.getVarSafe(variables, ComponentRef.stripSubscriptsAll(cref), if complete then SOME(sourceInfo()) else NONE());
      node := InstNode.VAR_NODE(InstNode.name(node), PointerWeak.downgrade(var));
    else
    end try;
  end lowerInstNode;

public
  function lowerComponentReferenceInstNode
    "Adds the pointer to a variable to a component reference. This function needs
    to be public since it is needed whenever a component reference is extracted
    from a variable."
    input output ComponentRef cref;
    input Pointer<Variable> var;
  algorithm
    cref := match cref
      local
        ComponentRef qual;

      case qual as ComponentRef.CREF()
        algorithm
          qual.node := ComponentRef.storeNode(InstNode.VAR_NODE(
            InstNode.name(ComponentRef.node(qual)), PointerWeak.downgrade(var)));
      then qual;

      else cref;
    end match;
  end lowerComponentReferenceInstNode;

  function lowerEquationIterators
    "lowers all iterators that occur in this equation and
    add the generated variables to a set"
    input output Equation eqn;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set;
  protected
    Iterator iter = Equation.getForIterator(eqn);
    list<ComponentRef> iterators;
  algorithm
    // get all iterators from the for-loop-frames (if there are any)
    (iterators, _) := Iterator.getFrames(iter);
    for iter in iterators loop
      UnorderedSet.add(lowerIterator(iter), set);
    end for;

    // get all iterators from the equation body
    Equation.map(eqn, function collectIterators(variables = variables, set = set));

    // for-statements need their iterator even if the body does not use it
    () := match eqn
      case Equation.ALGORITHM() algorithm
        for stmt in eqn.alg.statements loop
          Statement.apply(stmt, function collectStatementIterator(variables = variables, set = set));
        end for;
      then ();
      else ();
    end match;
  end lowerEquationIterators;

  function collectStatementIterator
    input Statement stmt;
    input VariablePointers variables;
    input UnorderedSet<VariablePointer> set;
  algorithm
    () := match stmt
      case Statement.FOR() algorithm
        collectIterator(stmt.iterator, variables, set);
      then ();
      else ();
    end match;
  end collectStatementIterator;

  function lowerIterator
    input ComponentRef iterator;
    output Pointer<Variable> var_ptr = lowerVariable(Variable.fromCref(iterator));
  end lowerIterator;

  function lowerIteratorCref
    input output ComponentRef iterator;
  algorithm
    iterator := BVariable.getVarName(lowerIterator(iterator));
  end lowerIteratorCref;

  function lowerIteratorExp
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.CREF() algorithm
        exp.cref := lowerIteratorCref(exp.cref);
      then exp;
      else exp;
    end match;
  end lowerIteratorExp;

  function lowerFunctions
    input output UnorderedMap<Path, Function> funcMap;
  algorithm
    UnorderedMap.apply(funcMap, function Differentiate.resolvePartialDerivatives(funcMap = funcMap));
  end lowerFunctions;

  function backenddaeinfo
    input BackendDAE bdae;
  algorithm
    if Flags.isSet(Flags.DUMP_BACKENDDAE_INFO) then
      () := match bdae
        local
          VarData varData;
          EqData eqData;
          String p_ode, p_alg, p_ode_e, p_alg_e, p_clk, p_ini, p_ini_0;
          String states, discretes, discrete_states, clocked_states, clocks, inputs, alg_locals;
          VariablePointers alg_local_vars;

        case MAIN(varData = varData as VarData.VAR_DATA_SIM(), eqData=EqData.EQ_DATA_SIM()) algorithm
          // collect partition size info
          p_ode   := intString(listLength(bdae.ode));
          p_alg   := intString(listLength(bdae.algebraic));
          p_ode_e := intString(listLength(bdae.ode_event));
          p_alg_e := intString(listLength(bdae.alg_event));
          p_clk   := "0";
          p_ini   := intString(listLength(bdae.init));
          p_ini_0 := if isSome(bdae.init_0) then intString(listLength(Util.getOption(bdae.init_0))) else "0";

          // collect variable info
          states          := intString(VariablePointers.scalarSize(varData.states)) + " (" + intString(VariablePointers.size(varData.states)) + ")";
          discretes       := intString(VariablePointers.scalarSize(varData.discretes)) + " (" + intString(VariablePointers.size(varData.discretes)) + ")";
          discrete_states := intString(VariablePointers.scalarSize(varData.discrete_states)) + " (" + intString(VariablePointers.size(varData.discrete_states)) + ")";
          clocked_states  := intString(VariablePointers.scalarSize(varData.clocked_states)) + " (" + intString(VariablePointers.size(varData.clocked_states)) + ")";
          clocks          := intString(VariablePointers.scalarSize(varData.clocks)) + " (" + intString(VariablePointers.size(varData.clocks)) + ")";
          inputs          := intString(VariablePointers.scalarSize(varData.top_level_inputs)) + " (" + intString(VariablePointers.size(varData.top_level_inputs)) + ")";
          alg_local_vars  := VariablePointers.fromList(List.filterOnTrue(VariablePointers.toList(varData.discretes), BVariable.isAlgorithmLocal));
          alg_locals      := intString(VariablePointers.scalarSize(alg_local_vars)) + " (" + intString(VariablePointers.size(alg_local_vars)) + ")";

          if Flags.isSet(Flags.DUMP_STATESELECTION_INFO) then
            states := states + " " + List.toString(VariablePointers.toList(varData.states), BVariable.nameString);
          else
            states := states + " ('-d=stateselection' for the list of states)";
          end if;

          if Flags.isSet(Flags.DUMP_DISCRETEVARS_INFO) then
            discretes := discretes + " " + List.toString(VariablePointers.toList(varData.discretes), BVariable.nameString);
            clocks := clocks + " " + List.toString(VariablePointers.toList(varData.clocks), BVariable.nameString);
            inputs := inputs + " " + List.toString(VariablePointers.toList(varData.top_level_inputs), BVariable.nameString);
            alg_locals := alg_locals + " " + List.toString(VariablePointers.toList(alg_local_vars), BVariable.nameString);
          else
            discretes := discretes + " ('-d=discreteinfo' for the list of discrete variables)";
            clocks := clocks + " ('-d=discreteinfo' for the list of clocks variables)";
            inputs := inputs + " ('-d=discreteinfo' for the list of top level inputs)";
            alg_locals := alg_locals + " ('-d=discreteinfo' for the list of algorithm local variables)";
          end if;

          if  Flags.isSet(Flags.DUMP_STATESELECTION_INFO) or Flags.isSet(Flags.DUMP_DISCRETEVARS_INFO) then
            discrete_states := discrete_states + " " + List.toString(VariablePointers.toList(varData.discrete_states), BVariable.nameString);
            clocked_states := clocked_states + " " + List.toString(VariablePointers.toList(varData.clocked_states), BVariable.nameString);
          else
            discrete_states := discrete_states + " ('-d=discreteinfo' or '-d=stateselection' for the list of discrete states)";
            clocked_states := clocked_states + " ('-d=discreteinfo' or '-d=stateselection' for the list of clocked states)";
          end if;

          Error.addCompilerNotification(
            "Partition statistics after passing the back-end:\n"
            + " * Number of ODE partitions: ..................... " + p_ode + "\n"
            + " * Number of algebraic partitions: ............... " + p_alg + "\n"
            + " * Number of ODE event partitions: ............... " + p_ode_e + "\n"
            + " * Number of algebraic event partitions: ......... " + p_alg_e + "\n"
            + " * Number of clocked partitions: ................. " + p_clk + "\n"
            + " * Number of initial partitions: ................. " + p_ini + "\n"
            + " * Number of initial(lambda=0) partitions: ....... " + p_ini_0);

          Error.addCompilerNotification(
            "Variable statistics after passing the back-end:\n"
            + " * Number of states: ............................. " + states + "\n"
            + " * Number of discrete states: .................... " + discrete_states + "\n"
            + " * Number of clocked states: ..................... " + clocked_states + "\n"
            + " * Number of discrete variables: ................. " + discretes + "\n"
            + " * Number of algorithm local variables: .......... " + alg_locals + "\n"
            + " * Number of clocks: ............................. " + clocks + "\n"
            + " * Number of top-level inputs: ................... " + inputs);

          // collect strong component info simulation
          strongcomponentinfo("Simulation", {bdae.ode, bdae.algebraic, bdae.ode_event, bdae.alg_event});
          // collect strong component info initialization
          strongcomponentinfo("Initialization", {bdae.init});
          if isSome(bdae.init_0) then
            strongcomponentinfo("Initialization (lambda=0)", {Util.getOption(bdae.init_0)});
          end if;

        then ();
      end match;
    end if;
  end backenddaeinfo;

  function strongcomponentinfo
    input String phase;
    input list<list<Partition>> systems;
  protected
    CountCollector c = CountCollector.COUNT_COLLECTOR(0,0,0,0,0,0,0,0,0,0,0,0);
    Pointer<CountCollector> collector_ptr = Pointer.create(c);
    String single_sc, multi_sc, for_sc, alg_sc;
  algorithm
    for lst in systems loop
      for system in lst loop
        Partition.mapStrongComponents(system, function StrongComponent.strongComponentInfo(collector_ptr = collector_ptr));
      end for;
    end for;
    c := Pointer.access(collector_ptr);
    single_sc := intString(c.single_scalar + c.single_array + c.single_record) + " (scalar:" + intString(c.single_scalar) + ", array:" + intString(c.single_array) + ", record:" + intString(c.single_record) + ")";
    multi_sc := intString(c.multi_algorithm + c.multi_when + c.multi_if) + " (algorithm:" + intString(c.multi_algorithm) + ", when:" + intString(c.multi_when) + ", if:" + intString(c.multi_if) + ", tuple:" + intString(c.multi_tpl) + ")";
    for_sc := intString(c.resizable_for + c.generic_for + c.entwined_for) + " (resizable: " + intString(c.resizable_for) + ", generic: " + intString(c.generic_for) + ", entwined:" + intString(c.entwined_for) + ")";
    alg_sc := intString(c.loop_lin + c.loop_nlin) + " (linear: " + intString(c.loop_lin) + ", nonlinear:" + intString(c.loop_nlin) + ")";

    Error.addCompilerNotification(
      "[" + phase + "] Strong Component statistics after passing the back-end:\n"
      + " * Number of single strong components: ........... " + single_sc + "\n"
      + " * Number of multi strong components: ............ " + multi_sc + "\n"
      + " * Number of for-loop strong components: ......... " + for_sc + "\n"
      + " * Number of algebraic-loop strong components: ... " + alg_sc);
  end strongcomponentinfo;

  function debugFollowEquations
    input BackendDAE bdae;
    input Option<UnorderedSet<String>> eq_filter_opt = NONE();
    input String str;
  algorithm
    () := match bdae
      local
        String tmp = "";

      case MAIN() algorithm
        tmp := StringUtil.headline_1("[debugFollowEquations]: " + str) + "\n";
        tmp := tmp + EqData.toString(bdae.eqData, 1, eq_filter_opt);
        print(tmp);
      then ();
      else ();
    end match;
  end debugFollowEquations;

  function debugLowering
    input BackendDAE bdae;
  algorithm
    () := match bdae
      case MAIN() algorithm
        EqData.map(bdae.eqData, checkLoweredCrefEqn);
        VariablePointers.mapPtr(VarData.getVariables(bdae.varData), checkLoweredCrefVar);
      then ();
      else ();
    end match;
  end debugLowering;

  function checkLoweredCrefVar
    input Pointer<Variable> var;
  protected
    UnorderedSet<ComponentRef> set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    BVariable.mapExp(var, function checkLoweredCrefExp(set = set));
    if not UnorderedSet.isEmpty(set) then
      print("[failtrace] the variable:\n" + BVariable.pointerToString(var) + "\n");
      print("[failtrace] has following non-lowered component references: " + List.toString(UnorderedSet.toList(set), ComponentRef.toString) + "\n");
    end if;
  end checkLoweredCrefVar;

  function checkLoweredCrefEqn
    input output Equation eqn;
  protected
    UnorderedSet<ComponentRef> set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    Equation.map(eqn, function checkLoweredCrefExp(set = set), SOME(function checkLoweredCref(set = set)));
    if not UnorderedSet.isEmpty(set) then
      print("[failtrace] the equation:\n" + Equation.toString(eqn) + "\n");
      print("[failtrace] has following non-lowered component references: " + List.toString(UnorderedSet.toList(set), ComponentRef.toString) + "\n");
    end if;
  end checkLoweredCrefEqn;

  function checkLoweredCrefExp
    input output Expression exp;
    input UnorderedSet<ComponentRef> set;
  algorithm
    () := match exp
      case Expression.CREF() algorithm
        checkLoweredCref(exp.cref, set);
      then ();
      else ();
    end match;
  end checkLoweredCrefExp;

  function checkLoweredCref
    input output ComponentRef cref;
    input UnorderedSet<ComponentRef> set;
  algorithm
    () := match cref
      case ComponentRef.CREF() guard InstNode.isVar(ComponentRef.node(cref)) then ();
      case ComponentRef.CREF() guard InstNode.isName(ComponentRef.node(cref)) then ();
      case ComponentRef.CREF() algorithm
        UnorderedSet.add(cref, set);
      then ();
      else ();
    end match;
  end checkLoweredCref;

  annotation(__OpenModelica_Interface="nbackend");
end NBackendDAE;

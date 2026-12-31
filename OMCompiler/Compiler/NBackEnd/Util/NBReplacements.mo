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

encapsulated uniontype NBReplacements
"file:        NBReplacements.mo
 package:     NBReplacements
 description:
  Replacements consists of a mapping between variables and expressions, the first binary tree of this type.
  To eliminate a variable from an equation system a replacement rule varname->expression is added to this
  datatype.
  To be able to update these replacement rules incrementally a backward lookup mechanism is also required.
  For instance, having a rule a->b and adding a rule b->c requires to find the first rule a->b and update it to
  a->c. This is what the second binary tree is used for.
"

protected
  // rename self import
  import Replacements = NBReplacements;

  // OF imports
  import Absyn;

  // NF imports
  import Binding = NFBinding;
  import Call = NFCall;
  import ComponentRef = NFComponentRef;
  import Expression = NFExpression;
  import FrontendInline = NFInline;
  import NFInstNode.InstNode;
  import InstContext = NFInstContext;
  import NFFunction.Function;
  import SimplifyExp = NFSimplifyExp;
  import Statement = NFStatement;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Typing = NFTyping;
  import Variable = NFVariable;

  // Backend imports
  import BVariable = NBVariable;
  import NBEquation.{EqData, Equation, EquationPointers};
  import Inline = NBInline;
  import Slice = NBSlice;
  import Solve = NBSolve;
  import StrongComponent = NBStrongComponent;
  import NBVariable.{VarData, VariablePointers};

  // Util
  import StringUtil;
  import UnorderedMap;
  import UnorderedSet;

public
// =========================================================================
//                     COMPONENT REFERENCE REPLACEMENT
// =========================================================================

  function single
    "performs a single replacement"
    input output Expression exp   "Replacement happens inside this expression";
    input Expression old          "Replaced by new";
    input Expression new          "Replaces old";
  protected
    function traverse
      input output Expression exp;
      input Expression old;
      input Expression new;
    algorithm
      exp := if Expression.isEqual(exp, old) then new else exp;
    end traverse;
  algorithm
    exp := Expression.map(exp, function traverse(old = old, new = new));
  end single;

  function simple
    "creates simple replacement rules for alias removal"
    input list<StrongComponent> comps;
    input UnorderedMap<ComponentRef, Expression> replacements;
  algorithm
    for comp in comps loop
      addSimple(comp, replacements);
    end for;
  end simple;

  function addSimple
    "ToDo: More cases!"
    input StrongComponent comp;
    input UnorderedMap<ComponentRef, Expression> replacements;
  algorithm
    () := match comp
      local
        ComponentRef varName;
        Equation solvedEq;
        Solve.Status status;
        Expression replace_exp;

      case StrongComponent.SINGLE_COMPONENT() algorithm
        // solve the equation for the variable
        varName := BVariable.getVarName(comp.var);
        (solvedEq, status, _) := Solve.solveBody(Pointer.access(comp.eqn), varName);
        if status == NBSolve.Status.EXPLICIT then
          // apply all previous replacements on the RHS
          SOME(replace_exp) := Equation.getRHS(solvedEq);
          replace_exp := Expression.map(replace_exp, function applySimpleExp(replacements = replacements));
          replace_exp := SimplifyExp.simplifyDump(replace_exp, true, getInstanceName());
          // add the new replacement rule
          addInputArgTpl((varName, replace_exp) , replacements, true);
        else
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because strong component cannot be solved explicitly: " + StrongComponent.toString(comp)});
          fail();
        end if;
      then ();

      case StrongComponent.SLICED_COMPONENT() algorithm
        // solve the equation for the variable
        varName := BVariable.getVarName(Slice.getT(comp.var));
        (solvedEq, status, _) := Solve.solveBody(Pointer.access(Slice.getT(comp.eqn)), varName);
        if status == NBSolve.Status.EXPLICIT then
          // apply all previous replacements on the RHS
          SOME(replace_exp) := Equation.getRHS(solvedEq);
          replace_exp := Expression.map(replace_exp, function applySimpleExp(replacements = replacements));
          replace_exp := SimplifyExp.simplifyDump(replace_exp, true, getInstanceName());
          // add the new replacement rule
          addInputArgTpl((varName, replace_exp) , replacements, true);
        else
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because strong component cannot be solved explicitly: " + StrongComponent.toString(comp)});
          fail();
        end if;
      then ();

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because strong component is not simple: " + StrongComponent.toString(comp)});
      then fail();
    end match;
  end addSimple;

  function applySimple
    "Used for alias removal.
    This should be applied before partitioning. Otherwise all systems have to be checked for jacobians
    and hessians on which this also has to be applied. Can be applied on single jacobians and hessians
    while removing simple equations on them."
    input EquationPointers equations;
    input VarData varData; // bindings
    input UnorderedMap<ComponentRef, Expression> replacements "rules for replacements are stored inside here";
    output list<Pointer<Equation>> changed = {} "the changed equations";
  protected
    ComponentRef aliasCref;
    Expression replacement;
    Pointer<Variable> var_ptr;
    Variable var;
  algorithm
    // do nothing if replacements are empty
    if UnorderedMap.isEmpty(replacements) then return; end if;
    (_, changed) := EquationPointers.mapExp(equations, function applySimpleExp(replacements = replacements), SOME(function applySimpleCref(replacements = replacements)));

    // apply on bindings (is this necessary?)
    () := match varData
      case VarData.VAR_DATA_SIM() algorithm
        VariablePointers.map(varData.variables, function applySimpleVar(replacements = replacements));
        VariablePointers.map(varData.aliasVars, function applySimpleVar(replacements = replacements));
      then ();
      case VarData.VAR_DATA_JAC() algorithm
        VariablePointers.map(varData.variables, function applySimpleVar(replacements = replacements));
      then ();
      case VarData.VAR_DATA_HES() algorithm
        VariablePointers.map(varData.variables, function applySimpleVar(replacements = replacements));
      then ();
    end match;

    // update alias variable bindings
    for entry in UnorderedMap.toList(replacements) loop
      (aliasCref, replacement) := entry;
      var_ptr := BVariable.getVarPointer(aliasCref, sourceInfo());
      var := Pointer.access(var_ptr);
      var.binding := Binding.update(var.binding, replacement);
      Pointer.update(var_ptr, var);
    end for;
  end applySimple;

  function applySimpleExp
    "Needs to be mapped with Expression.map()"
    input output Expression exp                               "Replacement happens inside this expression";
    input UnorderedMap<ComponentRef, Expression> replacements "rules for replacements are stored inside here";
  algorithm
    exp := match exp
      local
        Expression res;
        ComponentRef stripped;
        list<Subscript> subs;

      case Expression.CREF() algorithm
        if UnorderedMap.contains(exp.cref, replacements) then
          // the cref (with subscripts) is found in replacements
          res := UnorderedMap.getOrFail(exp.cref, replacements);
        else
          // try to strip the subscripts and see if that cref occurs
          stripped := ComponentRef.stripSubscriptsAll(exp.cref);
          if UnorderedMap.contains(stripped, replacements) then
            subs  := ComponentRef.subscriptsAllWithWholeFlat(exp.cref);
            res   := UnorderedMap.getOrFail(stripped, replacements);
            res   := Expression.applySubscripts(subs, res, true);
          else
            // do nothing
            res := exp;
          end if;
        end if;
      then res;
      else exp;
    end match;
  end applySimpleExp;

  function applySimpleCref
    "Needs to be used as funcCref in Equation.map() to replace crefs that appear
    as direct ComponentRef arguments (e.g. the state variable of a reinit statement)."
    input output ComponentRef cref;
    input UnorderedMap<ComponentRef, Expression> replacements;
  protected
    Expression replacement;
  algorithm
    cref := match UnorderedMap.get(cref, replacements)
      case SOME(Expression.CREF(cref = cref)) then cref;
      else cref;
    end match;
  end applySimpleCref;

  function applySimpleStrongComponent
    "Apply simple replacements to strong components"
    input output StrongComponent comp;
    input output UnorderedMap<ComponentRef, Expression> replacements;
  protected
    Equation eqn;
  algorithm
    // do nothing if replacements are empty
    if UnorderedMap.isEmpty(replacements) then return; end if;

    _ := match comp

      case comp as StrongComponent.SINGLE_COMPONENT()
        algorithm
          print("repl: "+UnorderedMap.toString(replacements, ComponentRef.toString, Expression.toString)+"\n");
          // apply replacements on comp.eqn
          eqn := Pointer.access(comp.eqn);
          print("eqn before: "+ Equation.toString(eqn)+"\n");
          eqn := Equation.map(eqn, function Replacements.applySimpleExp(replacements = replacements));
          print("eqn after: "+ Equation.toString(eqn)+"\n");
          Pointer.update(comp.eqn, eqn);
      then comp;
      else comp;
    end match;
  end applySimpleStrongComponent;

  function applySimpleVar
    "applys replacement on the variable binding expression"
    input output Variable var;
    input UnorderedMap<ComponentRef, Expression> replacements "rules for replacements are stored inside here";
  algorithm
    var := match var
      local
        Binding binding;
      case Variable.VARIABLE(binding = binding as Binding.TYPED_BINDING()) algorithm
        binding.bindingExp := Expression.map(binding.bindingExp, function applySimpleExp(replacements = replacements));
        var.binding := binding;
      then var;
      else var;
    end match;
  end applySimpleVar;

  function replaceVarPtr
    "replaces a pointer if there is a name replacement in the map"
    input output Pointer<Variable> var_ptr;
    input UnorderedMap<ComponentRef, ComponentRef> replacements;
  protected
    Option<ComponentRef> cref;
  algorithm
    cref := UnorderedMap.get(BVariable.getVarName(var_ptr), replacements);
    if isSome(cref) then
      var_ptr := BVariable.getVarPointer(Util.getOption(cref), sourceInfo());
    end if;
  end replaceVarPtr;

  function simpleToString
    input UnorderedMap<ComponentRef, Expression> replacements;
    output String str = "";
  protected
    list<tuple<ComponentRef, Expression>> entries;
    String constStr="", aliasStr="", nonTrivialStr="";
    ComponentRef key;
    Expression value;
  algorithm
    entries := UnorderedMap.toList(replacements);
    for entry in entries loop
      (key, value) := entry;
      if Expression.isConstNumber(value) then
        // constant alias
        constStr := constStr + "\t" + ComponentRef.toString(key) + "\t ==> \t" + Expression.toString(value) + "\n";
      elseif not Expression.isTrivialCref(value) then
        // non trivial alias
        nonTrivialStr := nonTrivialStr + "\t" + ComponentRef.toString(key) + "\t ==> \t" + Expression.toString(value) + "\n";
      else
        // trivial alias
        aliasStr := aliasStr + "\t" + ComponentRef.toString(key) + "\t ==> \t" + Expression.toString(value) + "\n";
      end if;
    end for;
    if constStr <> "" then
      str := str + StringUtil.headline_4("[dumprepl] Constant Replacements:") + constStr;
    end if;
    if aliasStr <> "" then
      str := str + StringUtil.headline_4("[dumprepl] Trivial Alias Replacements:") + aliasStr;
    end if;
    if nonTrivialStr <> "" then
      str := str + StringUtil.headline_4("[dumprepl] Nontrivial Alias Replacements:") + nonTrivialStr;
    end if;
  end simpleToString;

// =========================================================================
//                     FUNCTION BODY REPLACEMENT
// =========================================================================

  function replaceFunctions
    "replaces all function calls in the replacements map with their body expressions,
    if possible."
    input output EqData eqData;
    input VariablePointers variables;
    input UnorderedMap<Absyn.Path, Function> replacements;
  protected
    UnorderedMap<Expression, Expression> prev_replacements = UnorderedMap.new<Expression>(Expression.hash, Expression.isEqual);
  algorithm
    // do nothing if replacements are empty
    if UnorderedMap.isEmpty(replacements) then return; end if;
    eqData := EqData.mapExp(eqData, function applyFuncExp(replacements = replacements, prev_replacements = prev_replacements, variables = variables));
  end replaceFunctions;

  function applyFuncExp
    "Needs to be mapped with Expression.map()"
    input output Expression exp                                   "Replacement happens inside this expression";
    input UnorderedMap<Absyn.Path, Function> replacements         "rules for replacements are stored inside here";
    input UnorderedMap<Expression, Expression> prev_replacements  "previously found replacements that need not be done again";
    input VariablePointers variables;
  algorithm
    exp := match exp
      local
        Call call;
        Function fn;
        UnorderedMap<ComponentRef, Expression> local_replacements, field_replacements;
        list<ComponentRef> input_crefs;
        ComponentRef local_cref;
        Option<Expression> binding_exp_opt;
        Expression binding_exp, body_exp, res_exp;
        list<InstNode> event_nodes;
        Pointer<Boolean> events_lost;

      case Expression.CALL(call = call as Call.TYPED_CALL(fn = fn)) guard(UnorderedMap.contains(fn.path, replacements)) algorithm
        // check if the function was previously replaced
        res_exp := match UnorderedMap.get(exp, prev_replacements)
          case SOME(res_exp) then res_exp;
          else algorithm
            // use the function from the tree, in case it was changed
            fn := UnorderedMap.getOrFail(fn.path, replacements);

            // map all the inputs to the arguments and add to local replacement map
            local_replacements := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
            input_crefs := list(ComponentRef.fromNode(node, InstNode.getType(node)) for node in fn.inputs);
            // ToDo: rather use the function slots for this?
            for tpl in List.zip(input_crefs, call.arguments) loop
              addInputArgTpl(tpl, local_replacements, false);
            end for;

            // the inputs and local variables that keep the events of the arguments
            event_nodes := if fn.attributes.generateEvents then {} else list(Util.tuple21(tpl) for tpl guard(hasEvents(Util.tuple22(tpl))) in List.zip(fn.inputs, call.arguments));
            events_lost := Pointer.create(false);

            // add replacement rules for local (protected) variables
            for local_node in fn.locals loop
              local_cref      := ComponentRef.fromNode(local_node, InstNode.getType(local_node));
              binding_exp_opt := InstNode.getBindingExpOpt(local_node);
              if isSome(binding_exp_opt) then
                if not listEmpty(event_nodes) then
                  binding_exp := Util.getOption(binding_exp_opt);
                  if Expression.contains(binding_exp, function isCrefOf(nodes = event_nodes)) then
                    event_nodes := local_node :: event_nodes;
                  end if;
                  binding_exp_opt := SOME(wrapBodyEvents(binding_exp, event_nodes, events_lost));
                end if;
                // replace binding expression with already gathered input replacements
                binding_exp := Expression.map(Util.getOption(binding_exp_opt), function applySimpleExp(replacements = local_replacements));
              else
                // add a "wild" binding. This will result in unused outputs being ignored.
                binding_exp := Expression.CREF(Type.UNKNOWN(), ComponentRef.WILD());
              end if;
              if Type.isRecord(ComponentRef.getComponentType(local_cref)) then
                field_replacements := UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
                addInputArgTpl((local_cref, binding_exp), field_replacements, false);
                resolveReplacements(field_replacements);
                local_replacements := UnorderedMap.merge(local_replacements, field_replacements, sourceInfo());
              else
                addInputArgTpl((local_cref, binding_exp), local_replacements, false);
              end if;
            end for;

            // get the expression from function body (fails if its not a single replacable assignment)
            body_exp := Function.getSingleBodyExp(fn);
            body_exp := Expression.expandLets(body_exp);
            if not listEmpty(event_nodes) then
              body_exp := wrapBodyEvents(body_exp, event_nodes, events_lost);
            end if;
            // replace input withs arguments in expression
            body_exp := Expression.map(body_exp, function applySimpleExp(replacements = local_replacements));
            body_exp := FrontendInline.replaceFunctionalInputs(body_exp, fn, call.arguments);
            // if any of the inputs had an undetermined size, retype the new body
            if not List.all(input_crefs, ComponentRef.sizeKnown) then
              body_exp := Typing.typeExp(body_exp, NFInstContext.RHS, sourceInfo(), true);
            end if;

            // combine binaries and simplify
            body_exp := SimplifyExp.combineBinaries(body_exp);
            body_exp := SimplifyExp.simplifyDump(body_exp, true, getInstanceName());

            // replace body with possible nested functions
            res_exp := Expression.map(body_exp, function applyFuncExp(replacements = replacements, prev_replacements = prev_replacements, variables = variables));

            // wrap all event triggering expressions in noEvent() if the function is not supposed to trigger events
            if Pointer.access(events_lost) then
              // the events of the arguments can only be kept in a call
              res_exp := exp;
            elseif not fn.attributes.generateEvents and listEmpty(event_nodes) then
              res_exp := Expression.fakeMap(res_exp, wrapEvents);
            end if;

            // add the new replacement to the map
            UnorderedMap.add(exp, res_exp, prev_replacements);

            if Flags.isSet(Flags.DUMPBACKENDINLINE) then
              print("[" + getInstanceName() + "] Inlining: " + Expression.toString(exp) + "\n");
              print("-- Result: " + Expression.toString(body_exp) + "\n\n");
            end if;
          then res_exp;
        end match;
      then res_exp;

      else exp;
    end match;
  end applyFuncExp;

  function resolveReplacements
    "applies the replacements to each other, e.g. for the default values of
    record fields that depend on other fields."
    input UnorderedMap<ComponentRef, Expression> replacements;
  protected
    UnorderedSet<ComponentRef> visited = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    for cref in UnorderedMap.keyList(replacements) loop
      resolveReplacement(cref, replacements, visited);
    end for;
  end resolveReplacements;

  function resolveReplacement
    input ComponentRef cref;
    input UnorderedMap<ComponentRef, Expression> replacements;
    input UnorderedSet<ComponentRef> visited;
  algorithm
    if UnorderedMap.contains(cref, replacements) and not UnorderedSet.contains(cref, visited) then
      UnorderedSet.add(cref, visited);
      UnorderedMap.add(cref, Expression.map(UnorderedMap.getOrFail(cref, replacements),
        function resolveReplacementExp(replacements = replacements, visited = visited)), replacements);
    end if;
  end resolveReplacement;

  function resolveReplacementExp
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> replacements;
    input UnorderedSet<ComponentRef> visited;
  algorithm
    exp := match exp
      case Expression.CREF() algorithm
        resolveReplacement(exp.cref, replacements, visited);
        resolveReplacement(ComponentRef.stripSubscriptsAll(exp.cref), replacements, visited);
      then applySimpleExp(exp, replacements);
      else exp;
    end match;
  end resolveReplacementExp;

  function addInputArgTpl
    "adds an input to argument replacement and also adds
    all record children replacements."
    input tuple<ComponentRef, Expression> tpl;
    input UnorderedMap<ComponentRef, Expression> replacements;
    input Boolean lowered_lhs "true if the LHS has properly lowered (backend) crefs";
  protected
    ComponentRef cref;
    Expression arg;
    list<Expression> children_args;
    list<ComponentRef> children, tmp;
    Call call;
    Function fn;
  algorithm
    (cref, arg) := tpl;
    UnorderedMap.add(cref, arg, replacements);

    // also try to add record children replacements (throw error if impossible?)
    children := if lowered_lhs then BVariable.getRecordChildrenCref(cref) else ComponentRef.getRecordChildren(cref);
    if not listEmpty(children) then
      children_args := match arg

        // another local variable of the function
        case Expression.CREF(cref = ComponentRef.CREF()) guard(InstNode.isComponent(ComponentRef.node(arg.cref)))
        then list(Expression.fromCref(child) for child in ComponentRef.getRecordChildren(arg.cref));

        // if the argument is a cref, get its children
        case Expression.CREF() algorithm
          tmp := BVariable.getRecordChildrenCref(arg.cref);
        then list(recordChildArg(child) for child in tmp);

        // if it is a basic record, take its elements
        case Expression.RECORD()  then arg.elements;
        case Expression.TUPLE()   then arg.elements;

        // if the argument is a record constructor, map it to its attributes
        case Expression.CALL(call = call as Call.TYPED_CALL(fn = fn)) algorithm
          if Function.isDefaultRecordConstructor(fn) then
            children_args := call.arguments;
          else
            children_args := match getConstructorElements(fn)
              case SOME(children_args) then list(FrontendInline.replaceInputs(elem, fn, call.arguments) for elem in children_args);
              else Expression.getRecordElements(arg);
            end match;
          end if;
        then children_args;

        else Expression.getRecordElements(arg);
      end match;

      // check if children and children_args can be mapped to one another
      if List.compareLength(children, children_args) == 0 then
        for child_tpl in List.zip(children, children_args) loop
          addInputArgTpl(child_tpl, replacements, lowered_lhs);
        end for;
      end if;
    end if;
  end addInputArgTpl;

  function getConstructorElements
    "returns the record elements that a non default record constructor creates, in terms of its
    inputs. NONE() if it is no such constructor or if it can not be inlined."
    input Function fn;
    output Option<list<Expression>> elements = NONE();
  algorithm
    if Function.isNonDefaultRecordConstructor(fn) then
      elements := match FrontendInline.getConstructorRecord(fn)
        local
          list<Expression> fields;
        case SOME(Expression.RECORD(elements = fields))
        then SOME(if fn.attributes.generateEvents then fields else list(wrapEvents(field) for field in fields));
        else NONE();
      end match;
    end if;
  end getConstructorElements;

  function recordChildArg
    "constant record children are replaced by their literal binding, since constants
    are not assigned at runtime and are only referenced after inlining."
    input ComponentRef child;
    output Expression exp = Expression.fromCref(child);
  protected
    Pointer<Variable> var_ptr;
    Variable var;
    Option<Expression> binding;
  algorithm
    if listEmpty(ComponentRef.subscriptsAllFlat(child)) then
      var_ptr := BVariable.getVarPointer(child, sourceInfo());
      if BVariable.isConst(var_ptr) then
        var := Pointer.access(var_ptr);
        binding := Binding.typedExp(var.binding);
        if isSome(binding) and Expression.isLiteral(Util.getOption(binding)) then
          exp := Util.getOption(binding);
        end if;
      end if;
    end if;
  end recordChildArg;

  function hasEvents
    "returns true if the expression can trigger events"
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF()      then false;
      case Expression.CALL()      guard(Expression.isCallNamed(exp, "noEvent")) then false;
      case Expression.CALL()      guard(Expression.isCallNamed(exp, "sample"))  then true;
      case Expression.RELATION()  guard(not Type.isDiscrete(Expression.typeOf(exp.exp1)))
      then Expression.variability(exp) >= NFPrefixes.Variability.DISCRETE;
      else Expression.containsShallow(exp, hasEvents);
    end match;
  end hasEvents;

  function isCrefOf
    input Expression exp;
    input list<InstNode> nodes;
    output Boolean b;
  algorithm
    b := match exp
      case Expression.CREF(cref = ComponentRef.CREF())
      then List.any(nodes, function InstNode.refEqual(node2 = ComponentRef.node(ComponentRef.firstNonScope(exp.cref))));
      else false;
    end match;
  end isCrefOf;

  function wrapBodyEvents
    "wraps the events of a function body in noEvent(), but not the variables that keep the events of the arguments"
    input output Expression exp;
    input list<InstNode> event_nodes;
    input Pointer<Boolean> events_lost "true if a variable with events is part of a noEvent()";
  algorithm
    exp := match exp
      case Expression.CREF() then exp;

      case Expression.IF() algorithm
        exp.condition   := wrapConditionEvents(exp.condition, event_nodes, events_lost);
        exp.trueBranch  := wrapBodyEvents(exp.trueBranch, event_nodes, events_lost);
        exp.falseBranch := wrapBodyEvents(exp.falseBranch, event_nodes, events_lost);
      then exp;

      case Expression.RELATION()  then wrapConditionEvents(exp, event_nodes, events_lost);
      case Expression.LBINARY()   then wrapConditionEvents(exp, event_nodes, events_lost);
      case Expression.LUNARY()    then wrapConditionEvents(exp, event_nodes, events_lost);

      else Expression.mapShallow(exp, function wrapBodyEvents(event_nodes = event_nodes, events_lost = events_lost));
    end match;
  end wrapBodyEvents;

  function wrapConditionEvents
    input output Expression exp;
    input list<InstNode> event_nodes;
    input Pointer<Boolean> events_lost;
  algorithm
    exp := match exp
      case Expression.CREF() then exp;

      case _ guard(not Expression.contains(exp, function isCrefOf(nodes = event_nodes)))
      then if Expression.isLiteral(exp) then exp else wrapEvent(exp);

      // a discrete relation only changes at the events of its operands
      case Expression.RELATION() guard(not Type.isDiscrete(Expression.typeOf(exp.exp1))) algorithm
        Pointer.update(events_lost, true);
      then exp;

      case Expression.CALL() guard(Expression.isCallNamed(exp, "noEvent")) algorithm
        Pointer.update(events_lost, true);
      then exp;

      else Expression.mapShallow(exp, function wrapConditionEvents(event_nodes = event_nodes, events_lost = events_lost));
    end match;
  end wrapConditionEvents;

  function wrapEvents
    input output Expression exp;
  algorithm
    exp := match exp
      case Expression.IF() algorithm
        // wrap the condition in noEvent() if it does not have a noEvent() yet
        exp.condition   := if Expression.isCallNamed(exp.condition, "noEvent") then exp.condition else wrapEvent(exp.condition);
        exp.trueBranch  := Expression.mapShallow(exp.trueBranch, wrapEvents);
        exp.falseBranch := Expression.mapShallow(exp.falseBranch, wrapEvents);
      then exp;

      // wrap all relations in noEvent()
      case Expression.RELATION() then wrapEvent(exp);

      // wrap all logical binaries in noEvent()
      case Expression.LBINARY() then wrapEvent(exp);

      // wrap all logical unaries in noEvent()
      case Expression.LUNARY() then wrapEvent(exp);

      else Expression.mapShallow(exp, wrapEvents);
    end match;
  end wrapEvents;

  function wrapEvent
    input output Expression exp;
  algorithm
    exp := Expression.CALL(Call.makeTypedCall(
      fn          = NFBuiltinFuncs.NO_EVENT,
      args        = {exp},
      variability = Expression.variability(exp),
      purity      = NFPrefixes.Purity.PURE,
      returnType  = Expression.typeOf(exp)));
  end wrapEvent;

  annotation(__OpenModelica_Interface="nbackend");
end NBReplacements;

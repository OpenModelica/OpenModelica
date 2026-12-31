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

encapsulated package NFInstContext
  "Used by the instantation to keep track of in which context the instantiation is done."

  import ComponentRef = NFComponentRef;
  import NFInstNode.InstNode;

protected
  import Global;
  import Restriction = NFRestriction;

public
  type Type = Integer;

  // Flag values:
  constant Type NO_CONTEXT      = 0;
  // Global flags:
  constant Type RELAXED         = intBitLShift(1,  0); // Relaxed instantiation, used by e.g. checkModel.
  constant Type INSTANCE_API    = intBitLShift(1,  1); // Instantiation for the model instance API.
  constant Type FAST_LOOKUP     = intBitLShift(1,  2); // Only expand packages when doing lookup.
  constant Type SCRIPTING       = intBitLShift(1,  3); // Evaluating a script.

  constant Type GLOBAL_FLAGS    = intBitOr(intBitOr(RELAXED, SCRIPTING), intBitOr(INSTANCE_API, FAST_LOOKUP));

  // Scope flags:
  constant Type CLASS           = intBitLShift(1,  4); // In class.
  constant Type FUNCTION        = intBitLShift(1,  5); // In function.
  constant Type REDECLARED      = intBitLShift(1,  6); // In an element that will be replaced with a redeclare.
  constant Type ALGORITHM       = intBitLShift(1,  7); // In algorithm section.
  constant Type EQUATION        = intBitLShift(1,  8); // In equation section.
  constant Type INITIAL         = intBitLShift(1,  9); // In initial section.
  constant Type LHS             = intBitLShift(1, 10); // On left hand side of equality/assignment.
  constant Type RHS             = intBitLShift(1, 11); // On right hand side of equality/assignment.
  constant Type WHEN            = intBitLShift(1, 12); // In when equation/statement.
  constant Type CLOCKED         = intBitLShift(1, 13); // Part of a clocked when equation.
  constant Type FOR             = intBitLShift(1, 14); // In a for loop.
  constant Type IF              = intBitLShift(1, 15); // In an if equation/statement.
  constant Type WHILE           = intBitLShift(1, 16); // In a while loop.
  constant Type NONEXPANDABLE   = intBitLShift(1, 17); // In non-parameter if/for.
  constant Type NOEVENT         = intBitLShift(1, 18); // Wrapped by noEvent.
  constant Type ITERATION_RANGE = intBitLShift(1, 19); // In range used for iteration.
  constant Type DIMENSION       = intBitLShift(1, 20); // In dimension.
  constant Type BINDING         = intBitLShift(1, 21); // In binding.
  constant Type CONDITION       = intBitLShift(1, 22); // In conditional expression.
  constant Type SUBSCRIPT       = intBitLShift(1, 23); // In subscript.
  constant Type SUBEXPRESSION   = intBitLShift(1, 24); // Part of a larger expression.
  constant Type CONNECT         = intBitLShift(1, 25); // Part of connect argument.
  constant Type ASSERT          = intBitLShift(1, 26); // Part of assert argument.
  constant Type ANNOTATION      = intBitLShift(1, 27); // Part of an annotation.

  // Combined flags:
  constant Type EQ_SUBEXPRESSION = intBitOr(EQUATION, SUBEXPRESSION);
  constant Type VALID_TYPENAME_SCOPE = intBitOr(ITERATION_RANGE, DIMENSION);
  constant Type DISCRETE_SCOPE = intBitOr(WHEN, intBitOr(INITIAL, FUNCTION));
  constant Type NON_EXP_FLAGS = intBitOr(GLOBAL_FLAGS, intBitOr(CLASS, intBitOr(FUNCTION, ANNOTATION)));

  function set
    input Type context;
    input Type flag;
    output Type newOrigin;
  algorithm
    newOrigin := intBitOr(context, flag);
    annotation(__OpenModelica_EarlyInline=true);
  end set;

  function unset
    input Type context;
    input Type flag;
    output Type newOrigin;
  algorithm
    newOrigin := intBitAnd(context, intBitNot(flag));
    annotation(__OpenModelica_EarlyInline=true);
  end unset;

  function isSet
    input Type context;
    input Type flag;
    output Boolean set;
  algorithm
    set := intBitAnd(context, flag) > 0;
    annotation(__OpenModelica_EarlyInline=true);
  end isSet;

  function isNotSet
    input Type context;
    input Type flag;
    output Boolean notSet;
  algorithm
    notSet := intBitAnd(context, flag) == 0;
    annotation(__OpenModelica_EarlyInline=true);
  end isNotSet;

  function clearScopeFlags
    input Type context;
    output Type outContext;
  algorithm
    outContext := intBitAnd(context, GLOBAL_FLAGS);
  end clearScopeFlags;

  function packageContext
    "Returns the context to use for the contents of a package that's looked up
     in the given context."
    input Type context;
    output Type outContext;
  algorithm
    outContext := intBitAnd(context, intBitOr(GLOBAL_FLAGS, REDECLARED));
  end packageContext;

  function clearExpFlags
    input Type context;
    output Type outContext;
  algorithm
    outContext := intBitAnd(context, NON_EXP_FLAGS);
  end clearExpFlags;

  function inRelaxed
    input Type context;
    output Boolean res = intBitAnd(context, RELAXED) > 0;
  end inRelaxed;

  function inInstanceAPI
    input Type context;
    output Boolean res = intBitAnd(context, INSTANCE_API) > 0;
  end inInstanceAPI;

  function inFastLookup
    input Type context;
    output Boolean res = intBitAnd(context, FAST_LOOKUP) > 0;
  end inFastLookup;

  function inScripting
    input Type context;
    output Boolean res = intBitAnd(context, SCRIPTING) > 0;
  end inScripting;

  function inApiMode
    "True while a scripting API function runs, for which the frontend is less strict."
    output Boolean res;
  algorithm
    res := match getGlobalRoot(Global.nfApiMode)
      case SOME(true) then true;
      else false;
    end match;
  end inApiMode;

  function setApiMode
    input Boolean apiMode;
    output Option<Boolean> oldApiMode = getGlobalRoot(Global.nfApiMode);
  algorithm
    setGlobalRoot(Global.nfApiMode, SOME(apiMode));
  end setApiMode;

  function restoreApiMode
    input Option<Boolean> oldApiMode;
  algorithm
    setGlobalRoot(Global.nfApiMode, oldApiMode);
  end restoreApiMode;

  function inClass
    input Type context;
    output Boolean res = intBitAnd(context, CLASS) > 0;
  end inClass;

  function inFunction
    input Type context;
    output Boolean res = intBitAnd(context, FUNCTION) > 0;
  end inFunction;

  function inRedeclared
    input Type context;
    output Boolean res = intBitAnd(context, REDECLARED) > 0;
  end inRedeclared;

  function inAlgorithm
    input Type context;
    output Boolean res = intBitAnd(context, ALGORITHM) > 0;
  end inAlgorithm;

  function inEquation
    input Type context;
    output Boolean res = intBitAnd(context, EQUATION) > 0;
  end inEquation;

  function inInitial
    input Type context;
    output Boolean res = intBitAnd(context, INITIAL) > 0;
  end inInitial;

  function onLHS
    input Type context;
    output Boolean res = intBitAnd(context, LHS) > 0;
  end onLHS;

  function onRHS
    input Type context;
    output Boolean res = intBitAnd(context, RHS) > 0;
  end onRHS;

  function inWhen
    input Type context;
    output Boolean res = intBitAnd(context, WHEN) > 0;
  end inWhen;

  function inClocked
    input Type context;
    output Boolean res = intBitAnd(context, CLOCKED) > 0;
  end inClocked;

  function inFor
    input Type context;
    output Boolean res = intBitAnd(context, FOR) > 0;
  end inFor;

  function inIf
    input Type context;
    output Boolean res = intBitAnd(context, IF) > 0;
  end inIf;

  function inWhile
    input Type context;
    output Boolean res = intBitAnd(context, WHILE) > 0;
  end inWhile;

  function inNonexpandable
    input Type context;
    output Boolean res = intBitAnd(context, NONEXPANDABLE) > 0;
  end inNonexpandable;

  function inIterationRange
    input Type context;
    output Boolean res = intBitAnd(context, ITERATION_RANGE) > 0;
  end inIterationRange;

  function inDimension
    input Type context;
    output Boolean res = intBitAnd(context, DIMENSION) > 0;
  end inDimension;

  function inBinding
    input Type context;
    output Boolean res = intBitAnd(context, BINDING) > 0;
  end inBinding;

  function inCondition
    input Type context;
    output Boolean res = intBitAnd(context, CONDITION) > 0;
  end inCondition;

  function inSubscript
    input Type context;
    output Boolean res = intBitAnd(context, SUBSCRIPT) > 0;
  end inSubscript;

  function inSubexpression
    input Type context;
    output Boolean res = intBitAnd(context, SUBEXPRESSION) > 0;
  end inSubexpression;

  function inConnect
    input Type context;
    output Boolean res = intBitAnd(context, CONNECT) > 0;
  end inConnect;

  function inNoEvent
    input Type context;
    output Boolean res = intBitAnd(context, NOEVENT) > 0;
  end inNoEvent;

  function inAssert
    input Type context;
    output Boolean res = intBitAnd(context, ASSERT) > 0;
  end inAssert;

  function inAnnotation
    input Type context;
    output Boolean res = intBitAnd(context, ANNOTATION) > 0;
  end inAnnotation;

  function inValidTypenameScope
    input Type context;
    output Boolean res = intBitAnd(context, intBitOr(ITERATION_RANGE, DIMENSION)) > 0;
  end inValidTypenameScope;

  function inDiscreteScope
    input Type context;
    output Boolean res = intBitAnd(context, intBitOr(WHEN, intBitOr(INITIAL, FUNCTION))) > 0;
  end inDiscreteScope;

  function inLoop
    input Type context;
    output Boolean res = intBitAnd(context, intBitOr(FOR, WHILE)) > 0;
  end inLoop;

  function inValidWhenScope
    input Type context;
    output Boolean res =
      intBitAnd(context, intBitOr(intBitOr(FUNCTION, WHILE), intBitOr(IF, intBitOr(FOR, WHEN)))) == 0;
  end inValidWhenScope;

  function isSingleExpression
    "Returns true if the given context indicates the expression is alone on
     either side of an equality/assignment."
    input Type context;
    output Boolean isSingle = context < ITERATION_RANGE - 1;
  end isSingleExpression;

  function nodeContext
    "Constructs a context for a node based on where the element that the node
     represents is declared rather than where it is used."
    input InstNode node;
    input Type currentContext;
    output Type nodeContext;
  protected
    InstNode parent;
    Restriction parent_res;
  algorithm
    // Copy the global flags from the current context.
    nodeContext := clearScopeFlags(currentContext);
    parent := InstNode.explicitParent(node);

    // Try to determine whether we're in a function or a class. Records might be
    // record constructors that should count as functions here, such record
    // constructors are always root classes.
    parent_res := InstNode.restriction(parent);
    nodeContext := if Restriction.isFunction(parent_res) or
                      Restriction.isRecord(parent_res) and InstNode.isRootClass(parent) then
      set(nodeContext, FUNCTION) else set(nodeContext, CLASS);
  end nodeContext;

  function crefContext
    "Like nodeContext, but for the component that a cref refers to. The context of
     a record member is the context of the component that has the record type."
    input ComponentRef cref;
    input Type currentContext;
    output Type crefContext;
  protected
    ComponentRef cr = cref;
    ComponentRef rest_cr = ComponentRef.rest(cref);
  algorithm
    while ComponentRef.isCref(rest_cr) and InstNode.isComponent(ComponentRef.node(rest_cr)) loop
      cr := rest_cr;
      rest_cr := ComponentRef.rest(cr);
    end while;

    crefContext := nodeContext(ComponentRef.node(cr), currentContext);
  end crefContext;

annotation(__OpenModelica_Interface="nf_frontend");
end NFInstContext;


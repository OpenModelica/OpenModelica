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

encapsulated package NFScalarize

import FlatModel = NFFlatModel;
import NFFlatten.FunctionTree;

protected
import Attributes = NFAttributes;
import NFBackendExtension.{BackendInfo, VariableAttributes};
import ExecStat.execStat;
import ComponentRef = NFComponentRef;
import Type = NFType;
import Expression = NFExpression;
import Binding = NFBinding;
import Equation = NFEquation;
import ExpressionIterator = NFExpressionIterator;
import Dimension = NFDimension;
import MetaModelica.Dangerous.listReverseInPlace;
import MetaModelica.Dangerous.arrayCreateNoInit;
import Variable = NFVariable;
import Component = NFComponent;
import NFPrefixes.Visibility;
import NFPrefixes.Variability;
import List;
import ElementSource;
import DAE;
import Statement = NFStatement;
import Algorithm = NFAlgorithm;
import ExpandExp = NFExpandExp;
import Record = NFRecord;
import StringUtil;
import NFInstNode.InstNode;
  import NFInstNode;
import SCode;

uniontype AttributeIterator
  record ATTRIBUTE_ITERATOR
    String name;
    NFBinding.Source source;
    Integer confidence;
    SourceInfo info;
    Mutable<ExpressionIterator> iterator;
  end ATTRIBUTE_ITERATOR;

  function create
    input tuple<String, Binding> attribute;
    output AttributeIterator iter;
  protected
    String name;
    Binding binding;
  algorithm
    (name, binding) := attribute;
    iter := ATTRIBUTE_ITERATOR(name, Binding.source(binding), Binding.confidence(binding),
      Binding.getInfo(binding), Mutable.create(ExpressionIterator.fromBinding(binding)));
  end create;

  function nextBinding
    input AttributeIterator iter;
    output tuple<String, Binding> binding;
  protected
    ExpressionIterator it;
    Expression exp;
  algorithm
    (it, exp) := ExpressionIterator.next(Mutable.access(iter.iterator));
    Mutable.update(iter.iterator, it);
    binding := (iter.name, Binding.makeFlat(exp, Variability.PARAMETER, iter.source, iter.info, iter.confidence));
  end nextBinding;
end AttributeIterator;

public
function scalarize
  input output FlatModel flatModel;
algorithm
  flatModel.variables := scalarizeVariables(flatModel.variables);
  flatModel.equations := Equation.mapExpList(flatModel.equations, expandComplexCref);
  flatModel.equations := scalarizeEquations(flatModel.equations);
  flatModel.initialEquations := Equation.mapExpList(flatModel.initialEquations, expandComplexCref);
  flatModel.initialEquations := scalarizeEquations(flatModel.initialEquations);
  flatModel.algorithms := list(scalarizeAlgorithm(a) for a in flatModel.algorithms);
  flatModel.initialAlgorithms := list(scalarizeAlgorithm(a) for a in flatModel.initialAlgorithms);

  execStat(getInstanceName());
end scalarize;

function scalarizeVariables
  input list<Variable> vars;
  input Boolean forceScalarize = false;
  output list<Variable> outVars = {};
algorithm
  for v in vars loop
    outVars := scalarizeVariable(v, outVars, forceScalarize);
  end for;

  outVars := listReverseInPlace(outVars);
end scalarizeVariables;

function scalarizeVariable
  input Variable var;
  input output list<Variable> vars = {};
  input Boolean forceScalarize = false;
protected
  ComponentRef name;
  Binding binding;
  Type ty, elem_ty;
  Visibility vis;
  Attributes attr;
  list<tuple<String, Binding>> ty_attr;
  SCode.Comment cmt;
  SourceInfo info;
  ExpressionIterator binding_iter = ExpressionIterator.NONE_ITERATOR();
  list<ComponentRef> crefs;
  Expression exp;
  list<AttributeIterator> ty_attr_iters;
  list<BackendInfo> backend_attributes;
  Variability bind_var;
  BackendInfo binfo;
  Binding.Source bind_src;
  Boolean has_binding;
  Integer confidence;
algorithm
  var.binding := Binding.mapExp(var.binding, expandComplexCref_traverser);

  if Type.isArray(var.ty) and Type.hasKnownSize(var.ty) then
    var.binding := Binding.mapExpShallow(var.binding, function setCallSize(ty = var.ty));

    try
      Variable.VARIABLE(name, ty, binding, vis, attr, ty_attr, _, cmt, info, binfo) := var;
      crefs := ComponentRef.scalarize(name, false);

      if listEmpty(crefs) then
        return;
      end if;

      has_binding := Binding.isBound(binding);
      bind_src := Binding.source(binding);
      confidence := Binding.confidence(binding);

      if has_binding then
        binding_iter := ExpressionIterator.fromExp(Binding.getTypedExp(binding));
        bind_var := Binding.variability(binding);

        // Avoid scalarizing the variable if it would result in indexing a
        // function call (#6267), unless the variable has attributes that must
        // be scalarized (#7485).
        if not forceScalarize and
           ExpressionIterator.isSubscriptedArrayCall(binding_iter) and
           not variableHasForcedScalarAttribute(var) then
          vars := var :: vars;
          return;
        end if;
      else
        bind_var := Variability.CONSTANT; // Not used
      end if;

      elem_ty := Type.arrayElementType(ty);
      ty_attr_iters := list(AttributeIterator.create(a) for a in ty_attr);
      backend_attributes := BackendInfo.scalarize(binfo, listLength(crefs));

      for cr in crefs loop
        if has_binding then
          (binding_iter, exp) := ExpressionIterator.next(binding_iter);
          binding := Binding.makeFlat(exp, bind_var, bind_src, info, confidence);
        end if;

        ty_attr := list(AttributeIterator.nextBinding(i) for i in ty_attr_iters);
        binfo :: backend_attributes := backend_attributes;
        vars := Variable.VARIABLE(cr, elem_ty, binding, vis, attr, ty_attr, {}, cmt, info, binfo) :: vars;
      end for;
    else
      Error.terminate(getInstanceName() + " failed on " +
        Variable.toString(var, printBindingType = true), var.info);
    end try;
  else
    vars := var :: vars;
  end if;
end scalarizeVariable;

protected function setCallSize
  "Gives a call the size of the variable it is bound to if the function does not
   declare the size of its output, e.g. Real x[2] = f() with output Real y[:]."
  input Type ty;
  input output Expression exp;
algorithm
  if Expression.isCall(exp) and not Type.hasKnownSize(Expression.typeOf(exp)) then
    exp := Expression.setType(ty, exp);
  end if;
end setCallSize;

public function scalarizeBackendVariable
  input Variable var;
  input List<Integer> indices = {};
  input Boolean resize = false "resizable dimensions with their resized size, the indices are positions in it";
  output list<Variable> vars = {};
protected
  list<ComponentRef> crefs;
  ExpressionIterator binding_iter;
  Binding binding;
  Variability bind_var;
  Binding.Source bind_src;
  Expression exp;
  Type elem_ty;
  BackendInfo binfo;
  list<BackendInfo> backend_attributes;
  Integer confidence;
algorithm
  try
    crefs               := listReverse(ComponentRef.scalarizeAll(ComponentRef.stripSubscriptsAll(var.name), resize));
    elem_ty             := Type.arrayElementType(var.ty);
    backend_attributes  := BackendInfo.scalarize(var.backendinfo, listLength(crefs));
    if Binding.isBound(var.binding) then
      binding_iter      := ExpressionIterator.fromExp(Binding.getTypedExp(var.binding), true, false);
      bind_var          := Binding.variability(var.binding);
      bind_src          := Binding.source(var.binding);
      confidence        := Binding.confidence(var.binding);
      vars := list(
        match cr
          case _ algorithm
            (binding_iter, exp) := ExpressionIterator.next(binding_iter);
            binding := Binding.makeFlat(exp, bind_var, bind_src, var.info, confidence);
            binfo :: backend_attributes := backend_attributes;
          then Variable.VARIABLE(cr, elem_ty, binding, var.visibility, var.attributes, {}, {}, var.comment, var.info, binfo);
        end match for cr in crefs
      );
    else
      vars := list(
        match cr
          case _ algorithm
            binfo :: backend_attributes := backend_attributes;
          then Variable.VARIABLE(cr, elem_ty, var.binding, var.visibility, var.attributes, {}, {}, var.comment, var.info, binfo);
        end match for cr in crefs
      );
    end if;
    // filter sliced variables
    // ToDo: do this more efficiently and not create them in the first place
    if not (listEmpty(indices) or listLength(indices) == listLength(vars)) then
      vars := List.keepPositions(vars, indices, zeroBased = true);
    end if;
  else
    Error.terminate(getInstanceName() + " failed for: " + Variable.toString(var), sourceInfo());
  end try;
end scalarizeBackendVariable;

function scalarizeComplexVariable
  "Scalarizes a complex variable to its elements. Assumes potential arrays
  have already been resolved with scalarizeVariable()."
  input Variable var;
  input output list<Variable> vars = {};
algorithm
  vars := match var.backendinfo.attributes
      local
        VariableAttributes attr;
        String name;
        Integer index;
        Variable elem_var;

    case attr as VariableAttributes.VAR_ATTR_RECORD() algorithm
      for tpl in UnorderedMap.toList(attr.indexMap) loop
        (name, index) := tpl;
        elem_var := var;
        elem_var.name := ComponentRef.prepend(elem_var.name, ComponentRef.rename(name, elem_var.name));
        elem_var.backendinfo := BackendInfo.setAttributes(elem_var.backendinfo, attr.childrenAttr[index], var.backendinfo.annotations);
        // update the types accordingly
        elem_var.ty := VariableAttributes.elemType(attr.childrenAttr[index]);
        elem_var.name := ComponentRef.setNodeType(elem_var.ty, elem_var.name);
        vars := elem_var :: vars;
      end for;
    then listReverse(vars);

    else {var};
  end match;
end scalarizeComplexVariable;

function expandComplexCref
  input output Expression exp;
algorithm
  exp := Expression.map(exp, expandComplexCref_traverser);
end expandComplexCref;

function expandComplexCref_traverser
  input output Expression exp;
algorithm
  () := match exp
    case Expression.CREF(ty = Type.ARRAY())
      algorithm
        // Expand crefs where any of the prefix nodes are arrays. For example if
        // b in a.b.c is SomeType[2] we expand it into {a.b[1].c, a.b[2].c}.
        // TODO: This is only done due to backend issues and shouldn't be
        //       necessary.
        if ComponentRef.isComplexArray(exp.cref) then
          exp := ExpandExp.expand(exp);
        end if;
      then
        ();

    else ();
  end match;
end expandComplexCref_traverser;

function scalarizeEquations
  input list<Equation> eql;
  input Boolean forceScalarize = false;
  output list<Equation> equations = {};
algorithm
  for eq in eql loop
    equations := scalarizeEquation(eq, equations, forceScalarize);
  end for;

  equations := listReverseInPlace(equations);
end scalarizeEquations;

function scalarizeEquation
  input Equation eq;
  input output list<Equation> equations;
  input Boolean forceScalarize = false;
algorithm
  equations := match eq
    local
      ExpressionIterator lhs_iter, rhs_iter;
      Expression lhs, rhs;
      Type ty;
      DAE.ElementSource src;
      Boolean scalarize;

    case Equation.EQUALITY(lhs = lhs, rhs = rhs, ty = ty, source = src)
        guard Type.isArray(ty)
      algorithm
        if forceScalarize or eq.scalarizeMode == NFEquation.ScalarizeMode.SCALARIZE then
          scalarize := true;
        elseif eq.scalarizeMode == NFEquation.ScalarizeMode.DONT_SCALARIZE then
          scalarize := false;
        elseif Expression.hasArrayCall(lhs) or Expression.hasArrayCall(rhs) then
          scalarize := false;
        else
          scalarize := true;
        end if;

        if scalarize then
          lhs_iter := ExpressionIterator.fromExp(lhs);
          rhs_iter := ExpressionIterator.fromExp(rhs);
          ty := Type.arrayElementType(ty);

          while ExpressionIterator.hasNext(lhs_iter) loop
            if not ExpressionIterator.hasNext(rhs_iter) then
              Error.addInternalError(getInstanceName() + " could not expand rhs " +
                Expression.toString(eq.rhs), ElementSource.getInfo(src));
            end if;

            (lhs_iter, lhs) := ExpressionIterator.next(lhs_iter);
            (rhs_iter, rhs) := ExpressionIterator.next(rhs_iter);
            equations := Equation.makeEquality(lhs, rhs, ty, src, InstNode.fromCell(eq.scope), origin = eq.origin) :: equations;
          end while;
        else
          equations := eq :: equations;
        end if;
      then
        equations;

    case Equation.CONNECT() then equations;

    case Equation.REINIT() guard Type.isArray(Expression.typeOf(eq.cref))
      algorithm
        lhs_iter := ExpressionIterator.fromExp(eq.cref);
        rhs_iter := ExpressionIterator.fromExp(eq.reinitExp);

        while ExpressionIterator.hasNext(lhs_iter) loop
          (lhs_iter, lhs) := ExpressionIterator.next(lhs_iter);
          (rhs_iter, rhs) := ExpressionIterator.next(rhs_iter);
          equations := Equation.REINIT(lhs, rhs, eq.scope, eq.source) :: equations;
        end while;
      then
        equations;

    case Equation.IF()
      then scalarizeIfEquation(eq.branches, eq.scope, eq.source, equations);

    case Equation.WHEN()
      then scalarizeWhenEquation(eq.branches, eq.scope, eq.source, equations);

    else eq :: equations;
  end match;
end scalarizeEquation;

function scalarizeIfEquation
  input list<Equation.Branch> branches;
  input NFInstNode.ScopeRef scope;
  input DAE.ElementSource source;
  input output list<Equation> equations;
protected
  list<Equation.Branch> bl = {};
  Expression cond;
  list<Equation> body;
  Variability var;
algorithm
  for b in branches loop
    Equation.Branch.BRANCH(cond, var, body) := b;
    body := scalarizeEquations(body);
    bl := Equation.makeBranch(cond, body, var) :: bl;
  end for;

  // An empty branch still blocks the branches after it, only trailing ones can go.
  bl := List.trim(bl, Equation.Branch.isEmpty);

  // Add the scalarized if equation to the list of equations unless we don't
  // have any branches left.
  if not listEmpty(bl) then
    equations := Equation.IF(listReverseInPlace(bl), scope, source) :: equations;
  end if;
end scalarizeIfEquation;

function scalarizeWhenEquation
  input list<Equation.Branch> branches;
  input NFInstNode.ScopeRef scope;
  input DAE.ElementSource source;
  input output list<Equation> equations;
protected
  list<Equation.Branch> bl = {};
  Expression cond;
  list<Equation> body;
  Variability var;
algorithm
  for b in branches loop
    Equation.Branch.BRANCH(cond, var, body) := b;
    body := scalarizeEquations(body);

    if Type.isArray(Expression.typeOf(cond)) then
      cond := ExpandExp.expand(cond);
    end if;

    bl := Equation.makeBranch(cond, body, var) :: bl;
  end for;

  equations := Equation.WHEN(listReverseInPlace(bl), scope, source) :: equations;
end scalarizeWhenEquation;

function scalarizeAlgorithm
  input output Algorithm alg;
algorithm
  alg.statements := scalarizeStatements(alg.statements);
end scalarizeAlgorithm;

function scalarizeStatements
  input list<Statement> stmts;
  output list<Statement> statements = {};
algorithm
  for s in stmts loop
    statements := scalarizeStatement(s, statements);
  end for;

  statements := listReverseInPlace(statements);
end scalarizeStatements;

function scalarizeStatement
  input Statement stmt;
  input output list<Statement> statements;
algorithm
  statements := match stmt
    case Statement.FOR()
      then Statement.FOR(stmt.iterator, stmt.range, scalarizeStatements(stmt.body), stmt.forType, stmt.source, stmt.sub_iters) :: statements;

    case Statement.IF()
      then scalarizeIfStatement(stmt.branches, stmt.source, statements);

    case Statement.WHEN()
      then scalarizeWhenStatement(stmt.branches, stmt.source, statements);

    case Statement.WHILE()
      then Statement.WHILE(stmt.condition, scalarizeStatements(stmt.body), stmt.source) :: statements;

    case Statement.ASSIGNMENT() guard Type.isRecord(Type.arrayElementType(stmt.ty))
      then scalarizeRecordAssignment(stmt.lhs, stmt.rhs, stmt.ty, stmt.source, statements);

    else stmt :: statements;
  end match;
end scalarizeStatement;

function scalarizeRecordAssignment
  "The elements of a record array and the members of a record are separate
   variables in a model. So arrays, and records that are copied from an element
   of an array, are assigned part by part, unless the assignment uses a part
   that it changes."
  input Expression lhs;
  input Expression rhs;
  input Type ty;
  input DAE.ElementSource source;
  input output list<Statement> statements;
protected
  ExpressionIterator lhs_iter, rhs_iter;
  Expression lhs_exp, rhs_exp;
algorithm
  if usesAssignedPart(lhs, rhs) then
    statements := Statement.ASSIGNMENT(lhs, rhs, ty, source) :: statements;
  elseif Type.isArray(ty) and not Expression.hasArrayCall(rhs) then
    lhs_iter := ExpressionIterator.fromExp(lhs);
    rhs_iter := ExpressionIterator.fromExp(rhs);

    while ExpressionIterator.hasNext(lhs_iter) loop
      (lhs_iter, lhs_exp) := ExpressionIterator.next(lhs_iter);
      (rhs_iter, rhs_exp) := ExpressionIterator.next(rhs_iter);
      statements := scalarizeRecordAssignment(lhs_exp, rhs_exp, Type.arrayElementType(ty), source, statements);
    end while;
  elseif Type.isRecord(ty) and Expression.isCref(lhs) and Expression.isCref(rhs) and
         ComponentRef.hasSubscripts(Expression.toCref(rhs)) then
    for field in Type.recordFields(ty) loop
      if Record.Field.isInput(field) then
        lhs_exp := Expression.recordElement(Record.Field.name(field), lhs);
        rhs_exp := Expression.recordElement(Record.Field.name(field), rhs);
        statements := scalarizeStatement(Statement.ASSIGNMENT(lhs_exp, rhs_exp, Expression.typeOf(lhs_exp), source), statements);
      end if;
    end for;
  else
    statements := Statement.ASSIGNMENT(lhs, rhs, ty, source) :: statements;
  end if;
end scalarizeRecordAssignment;

function usesAssignedPart
  "Whether the right side, or a subscript of the left side, contains the left side or a part of it."
  input Expression lhs;
  input Expression rhs;
  output Boolean res = Expression.contains(rhs, function isPartOf(exp2 = lhs)) or
    (Expression.isCref(lhs) and ComponentRef.containsExp(Expression.toCref(lhs), function isPartOf(exp2 = lhs)));
end usesAssignedPart;

function isPartOf
  "Whether one of two crefs is the other one or a part of it, ignoring subscripts."
  input Expression exp1;
  input Expression exp2;
  output Boolean res;
protected
  String s1, s2;
algorithm
  res := match (exp1, exp2)
    case (Expression.CREF(), Expression.CREF())
      algorithm
        s1 := ComponentRef.toString(ComponentRef.stripSubscriptsAll(exp1.cref)) + ".";
        s2 := ComponentRef.toString(ComponentRef.stripSubscriptsAll(exp2.cref)) + ".";
      then
        StringUtil.startsWith(s1, s2) or StringUtil.startsWith(s2, s1);

    else false;
  end match;
end isPartOf;

function scalarizeIfStatement
  input list<tuple<Expression, list<Statement>>> branches;
  input DAE.ElementSource source;
  input output list<Statement> statements;
protected
  list<tuple<Expression, list<Statement>>> bl = {};
  Expression cond;
  list<Statement> body;
algorithm
  for b in branches loop
    (cond, body) := b;
    bl := (cond, scalarizeStatements(body)) :: bl;
  end for;

  // An empty branch still blocks the branches after it, only trailing ones can go.
  while not listEmpty(bl) loop
    (_, body) := listHead(bl);
    if not listEmpty(body) then
      break;
    end if;
    bl := listRest(bl);
  end while;

  // Add the scalarized if statement to the list of statements unless we don't
  // have any branches left.
  if not listEmpty(bl) then
    statements := Statement.IF(listReverseInPlace(bl), source) :: statements;
  end if;
end scalarizeIfStatement;

function scalarizeWhenStatement
  input list<tuple<Expression, list<Statement>>> branches;
  input DAE.ElementSource source;
  input output list<Statement> statements;
protected
  list<tuple<Expression, list<Statement>>> bl = {};
  Expression cond;
  list<Statement> body;
algorithm
  for b in branches loop
    (cond, body) := b;
    body := scalarizeStatements(body);

    if Type.isArray(Expression.typeOf(cond)) then
      cond := ExpandExp.expand(cond);
    end if;

    bl := (cond, body) :: bl;
  end for;

  statements := Statement.WHEN(listReverseInPlace(bl), source) :: statements;
end scalarizeWhenStatement;

function variableHasForcedScalarAttribute
  input Variable var;
  output Boolean res;
algorithm
  for attribute in {"min", "max", "nominal"} loop
    if Binding.isBound(Variable.lookupTypeAttribute(attribute, var)) then
      res := true;
      return;
    end if;
  end for;

  res := false;
end variableHasForcedScalarAttribute;

annotation(__OpenModelica_Interface="nf_frontend");
end NFScalarize;

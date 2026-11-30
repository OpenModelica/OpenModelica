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

encapsulated package NFPDEModelica
"Rewrites the PDEModelica1 extension (-g=PDEModelica) into Modelica before
 instantiation. A field becomes an array over the grid of its domain, and an
 equation with indomain becomes equations at the grid points of the region:
 pder(u, x) is the central difference and pder(u, x, x) the second
 difference. A field that pder differentiates gets the ghost cells u$ghostL
 and u$ghostR outside the grid, which the boundary conditions define."

import Absyn;
import SCode;

protected
import AbsynUtil;
import Error;
import List;
import SCodeUtil;
import UnorderedMap;
import UnorderedSet;
import Util;

uniontype Field
  record FIELD
    String name;
    Absyn.ComponentRef domain;
    String classPath "The class that declares the field.";
  end FIELD;
end Field;

uniontype ClassData
  record CLASS_DATA
    list<Field> fields "The fields that the class declares.";
    list<Absyn.Path> extendsPaths;
    list<String> pderFields "The fields that pder differentiates in the class.";
  end CLASS_DATA;
end ClassData;

uniontype GridPoint
  record GRID_POINT
    Absyn.Exp index;
    Boolean isLeft "The index is 1.";
    Boolean isRight "The index is N.";
    Boolean isBoundary "A boundary condition, the fields are the ghost cells.";
    Absyn.ComponentRef domain;
    list<String> fields;
    SourceInfo info;
  end GRID_POINT;
end GridPoint;

constant String ITERATOR = "$i";
constant Integer MAX_EXTENDS_DEPTH = 100;

public
function rewriteProgram
  input output SCode.Program program;
protected
  UnorderedMap<String, ClassData> classes = UnorderedMap.new<ClassData>(stringHashDjb2, stringEq);
  UnorderedSet<String> ghosts;
algorithm
  for cls in program loop
    collectClass(cls, "", classes);
  end for;

  ghosts := findGhostCells(classes);
  program := list(rewriteClass(cls, "", classes, ghosts) for cls in program);
end rewriteProgram;

protected
function classPathOf
  input String parentPath;
  input String name;
  output String path = if stringEmpty(parentPath) then name else parentPath + "." + name;
end classPathOf;

function partsOf
  input SCode.ClassDef classDef;
  output Option<SCode.ClassDef> parts;
algorithm
  parts := match classDef
    case SCode.PARTS() then SOME(classDef);
    case SCode.CLASS_EXTENDS() then partsOf(classDef.composition);
    else NONE();
  end match;
end partsOf;

function collectClass
  input SCode.Element element;
  input String parentPath;
  input UnorderedMap<String, ClassData> classes;
protected
  String path;
  list<Field> fields = {};
  list<Absyn.Path> exts = {};
  list<String> pder_fields = {};
  SCode.ClassDef parts;
algorithm
  () := match element
    case SCode.CLASS()
      algorithm
        path := classPathOf(parentPath, element.name);

        () := match partsOf(element.classDef)
          case SOME(parts as SCode.PARTS())
            algorithm
              for e in parts.elementLst loop
                () := match e
                  case SCode.COMPONENT(attributes = SCode.ATTR(isField = Absyn.FIELD()))
                    algorithm
                      fields := FIELD(e.name, fieldDomain(e), path) :: fields;
                    then
                      ();

                  case SCode.EXTENDS()
                    algorithm
                      exts := e.baseClassPath :: exts;
                    then
                      ();

                  case SCode.CLASS()
                    algorithm
                      collectClass(e, path, classes);
                    then
                      ();

                  else ();
                end match;
              end for;

              pder_fields := List.fold(parts.normalEquationLst, pderFieldsInEquation, {});
              pder_fields := List.fold(parts.initialEquationLst, pderFieldsInEquation, pder_fields);
            then
              ();

          else ();
        end match;

        UnorderedMap.add(path, CLASS_DATA(fields, exts, pder_fields), classes);
      then
        ();

    else ();
  end match;
end collectClass;

function fieldDomain
  input SCode.Element field;
  output Absyn.ComponentRef domain;
protected
  SCode.Mod mod;
algorithm
  SCode.COMPONENT(modifications = mod) := field;

  () := match mod
    case SCode.MOD()
      algorithm
        for m in mod.subModLst loop
          () := match m
            case SCode.NAMEMOD(ident = "domain", mod = SCode.MOD(binding = SOME(Absyn.CREF(domain))))
              algorithm
                return;
              then
                ();

            else ();
          end match;
        end for;
      then
        ();

    else ();
  end match;

  Error.addSourceMessageAndFail(Error.PDEModelica_ERROR,
    {"Field variable '" + SCodeUtil.elementName(field) + "' has no domain modifier."}, SCodeUtil.elementInfo(field));
end fieldDomain;

function pderFieldsInEquation
  input SCode.Equation eq;
  input output list<String> fields;
algorithm
  () := match eq
    case SCode.EQ_PDE()
      algorithm
        (_, fields) := AbsynUtil.traverseExp(eq.expLeft, pderFieldsInExp, fields);
        (_, fields) := AbsynUtil.traverseExp(eq.expRight, pderFieldsInExp, fields);
      then
        ();

    else ();
  end match;
end pderFieldsInEquation;

function pderFieldsInExp
  input output Absyn.Exp exp;
  input output list<String> fields;
algorithm
  () := match exp
    local
      String name;

    case Absyn.CALL(function_ = Absyn.CREF_IDENT(name = "pder"),
        functionArgs = Absyn.FUNCTIONARGS(args = Absyn.CREF(Absyn.CREF_IDENT(name = name)) :: _))
      algorithm
        fields := List.unionElt(name, fields);
      then
        ();

    else ();
  end match;
end pderFieldsInExp;

function resolveClass
  "Finds the class that an extends clause in the given class refers to, by
   looking in the enclosing scopes of the class."
  input Absyn.Path path;
  input String classPath;
  input UnorderedMap<String, ClassData> classes;
  output Option<String> resolved = NONE();
protected
  String name, scope, candidate;
algorithm
  if AbsynUtil.pathIsFullyQualified(path) then
    name := AbsynUtil.pathString(AbsynUtil.makeNotFullyQualified(path));
    if UnorderedMap.contains(name, classes) then
      resolved := SOME(name);
    end if;
    return;
  end if;

  name := AbsynUtil.pathString(path);
  scope := classPath;

  while not stringEmpty(scope) loop
    scope := parentPath(scope);
    candidate := classPathOf(scope, name);

    if UnorderedMap.contains(candidate, classes) then
      resolved := SOME(candidate);
      return;
    end if;
  end while;
end resolveClass;

function parentPath
  input String path;
  output String parent;
protected
  list<String> parts = Util.stringSplitAtChar(path, ".");
algorithm
  parent := stringDelimitList(List.stripLast(parts), ".");
end parentPath;

function visibleFields
  "The fields that the class declares or inherits."
  input String classPath;
  input UnorderedMap<String, ClassData> classes;
  input Integer depth = 0;
  output list<Field> fields = {};
protected
  ClassData data;
  list<list<Field>> inherited = {};
algorithm
  if depth > MAX_EXTENDS_DEPTH then
    return;
  end if;

  data := UnorderedMap.getOrFail(classPath, classes);

  for ext in data.extendsPaths loop
    () := match resolveClass(ext, classPath, classes)
      local
        String base;

      case SOME(base)
        algorithm
          inherited := visibleFields(base, classes, depth + 1) :: inherited;
        then
          ();

      else ();
    end match;
  end for;

  fields := listAppend(data.fields, List.flatten(listReverse(inherited)));
end visibleFields;

function findGhostCells
  "Returns classPath.fieldName for each field that pder differentiates in the
   class that declares it or in a class that inherits it."
  input UnorderedMap<String, ClassData> classes;
  output UnorderedSet<String> ghosts = UnorderedSet.new<String>(stringHashDjb2, stringEq);
protected
  list<Field> fields;
algorithm
  for entry in UnorderedMap.toList(classes) loop
    () := match entry
      local
        String path;
        ClassData data;

      case (path, data as CLASS_DATA()) guard not listEmpty(data.pderFields)
        algorithm
          fields := visibleFields(path, classes);

          for name in data.pderFields loop
            for f in fields loop
              if f.name == name then
                UnorderedSet.add(f.classPath + "." + name, ghosts);
                break;
              end if;
            end for;
          end for;
        then
          ();

      else ();
    end match;
  end for;
end findGhostCells;

function rewriteClass
  input output SCode.Element element;
  input String parentPath;
  input UnorderedMap<String, ClassData> classes;
  input UnorderedSet<String> ghosts;
algorithm
  () := match element
    case SCode.CLASS()
      algorithm
        element.classDef := rewriteClassDef(element.classDef,
          classPathOf(parentPath, element.name), classes, ghosts);
      then
        ();

    else ();
  end match;
end rewriteClass;

function rewriteClassDef
  input output SCode.ClassDef classDef;
  input String classPath;
  input UnorderedMap<String, ClassData> classes;
  input UnorderedSet<String> ghosts;
protected
  list<SCode.Element> elements = {};
  list<Field> fields;
algorithm
  () := match classDef
    case SCode.PARTS()
      algorithm
        for e in classDef.elementLst loop
          elements := match e
            case SCode.COMPONENT(attributes = SCode.ATTR(isField = Absyn.FIELD()))
              then
                if UnorderedSet.contains(classPath + "." + e.name, ghosts) then
                  listAppend(listReverse(ghostCells(e)), rewriteField(e) :: elements)
                else
                  rewriteField(e) :: elements;

            case SCode.CLASS() then rewriteClass(e, classPath, classes, ghosts) :: elements;
            else e :: elements;
          end match;
        end for;

        classDef.elementLst := listReverse(elements);

        if List.any(classDef.normalEquationLst, isPDEEquation) or
           List.any(classDef.initialEquationLst, isPDEEquation) then
          fields := visibleFields(classPath, classes);
          classDef.normalEquationLst := List.flatten(list(rewriteEquation(eq, fields) for eq in classDef.normalEquationLst));
          classDef.initialEquationLst := List.flatten(list(rewriteEquation(eq, fields) for eq in classDef.initialEquationLst));
        end if;
      then
        ();

    case SCode.CLASS_EXTENDS()
      algorithm
        classDef.composition := rewriteClassDef(classDef.composition, classPath, classes, ghosts);
      then
        ();

    else ();
  end match;
end rewriteClassDef;

function isPDEEquation
  input SCode.Equation eq;
  output Boolean res;
algorithm
  res := match eq
    case SCode.EQ_PDE() then true;
    else false;
  end match;
end isPDEEquation;

function rewriteField
  "field Real u(domain = omega, start = s) => Real u[omega.N](each start = s)"
  input output SCode.Element field;
protected
  Absyn.ComponentRef domain = fieldDomain(field);
  SCode.Attributes attr;
algorithm
  () := match field
    case SCode.COMPONENT(attributes = attr as SCode.ATTR())
      algorithm
        attr.arrayDims := Absyn.SUBSCRIPT(domainMember(domain, "N")) :: attr.arrayDims;
        attr.isField := Absyn.NONFIELD();
        field.attributes := attr;
        field.modifications := removeSubMods(field.modifications, {"domain"}, addEach = true);
      then
        ();
  end match;
end rewriteField;

function ghostCells
  input SCode.Element field;
  output list<SCode.Element> ghosts;
protected
  SCode.Element ghost = field;
  SCode.Attributes attr;
algorithm
  () := match ghost
    case SCode.COMPONENT(attributes = attr as SCode.ATTR())
      algorithm
        attr.isField := Absyn.NONFIELD();
        ghost.attributes := attr;
        ghost.modifications := removeSubMods(ghost.modifications, {"domain", "start"}, addEach = false);
      then
        ();
  end match;

  ghosts := {setComponentName(ghost, ghostName(SCodeUtil.elementName(field), true)),
             setComponentName(ghost, ghostName(SCodeUtil.elementName(field), false))};
end ghostCells;

function setComponentName
  input output SCode.Element element;
  input String name;
algorithm
  () := match element
    case SCode.COMPONENT()
      algorithm
        element.name := name;
      then
        ();
  end match;
end setComponentName;

function ghostName
  input String field;
  input Boolean left;
  output String name = field + (if left then "$ghostL" else "$ghostR");
end ghostName;

function removeSubMods
  input output SCode.Mod mod;
  input list<String> names;
  input Boolean addEach;
algorithm
  () := match mod
    case SCode.MOD()
      algorithm
        mod.subModLst := list(if addEach then setEach(m) else m
          for m guard not listMember(m.ident, names) in mod.subModLst);
      then
        ();

    else ();
  end match;
end removeSubMods;

function setEach
  input output SCode.SubMod subMod;
protected
  SCode.Mod mod;
algorithm
  () := match subMod
    case SCode.NAMEMOD(mod = mod as SCode.MOD())
      algorithm
        mod.eachPrefix := SCode.EACH();
        subMod.mod := mod;
      then
        ();

    else ();
  end match;
end setEach;

function domainMember
  input Absyn.ComponentRef domain;
  input String name;
  input list<Absyn.Subscript> subscripts = {};
  output Absyn.Exp exp = Absyn.CREF(AbsynUtil.joinCrefs(domain, Absyn.CREF_IDENT(name, subscripts)));
end domainMember;

function rewriteEquation
  input SCode.Equation eq;
  input list<Field> fields;
  output list<SCode.Equation> eqs;
algorithm
  eqs := match eq
    case SCode.EQ_PDE() then discretize(eq, fields);
    else {eq};
  end match;
end rewriteEquation;

function discretize
  input SCode.Equation eq;
  input list<Field> fields;
  output list<SCode.Equation> eqs;
protected
  Absyn.ComponentRef domain;
  String region;
  list<String> field_names;
  Absyn.Exp n, lhs, rhs, i;
  SourceInfo info;
  Boolean has_pder;
algorithm
  SCode.EQ_PDE(expLeft = lhs, expRight = rhs, domain = domain, info = info) := eq;
  (domain, region) := splitDomain(domain);
  field_names := list(f.name for f guard AbsynUtil.crefEqual(f.domain, domain) in fields);

  if listEmpty(field_names) then
    Error.addSourceMessageAndFail(Error.PDEModelica_ERROR,
      {"There are no fields defined within the domain of this equation."}, info);
  end if;

  n := domainMember(domain, "N");

  eqs := match region
    case "left"
      algorithm
        (lhs, _) := AbsynUtil.traverseExp(lhs, function extrapolate(index = Absyn.INTEGER(1), next = Absyn.INTEGER(2)), 0);
        (rhs, _) := AbsynUtil.traverseExp(rhs, function extrapolate(index = Absyn.INTEGER(1), next = Absyn.INTEGER(2)), 0);
      then
        {gridEquation(lhs, rhs, eq, GRID_POINT(Absyn.INTEGER(1), true, false, true, domain, field_names, info))};

    case "right"
      algorithm
        (lhs, _) := AbsynUtil.traverseExp(lhs, function extrapolate(index = n, next = minusOne(n)), 0);
        (rhs, _) := AbsynUtil.traverseExp(rhs, function extrapolate(index = n, next = minusOne(n)), 0);
      then
        {gridEquation(lhs, rhs, eq, GRID_POINT(n, false, true, true, domain, field_names, info))};

    else
      algorithm
        i := Absyn.CREF(Absyn.CREF_IDENT(ITERATOR, {}));
        has_pder := hasPder(lhs) or hasPder(rhs);
      then
        if has_pder then
          {gridEquation(lhs, rhs, eq, GRID_POINT(Absyn.INTEGER(1), true, false, false, domain, field_names, info)),
           forEquation(Absyn.INTEGER(2), minusOne(n),
             gridEquation(lhs, rhs, eq, GRID_POINT(i, false, false, false, domain, field_names, info)), eq),
           gridEquation(lhs, rhs, eq, GRID_POINT(n, false, true, false, domain, field_names, info))}
        else
          {forEquation(Absyn.INTEGER(1), n,
             gridEquation(lhs, rhs, eq, GRID_POINT(i, false, false, false, domain, field_names, info)), eq)};
  end match;
end discretize;

function splitDomain
  "omega => (omega, interior), omega.left => (omega, left)"
  input Absyn.ComponentRef cref;
  output Absyn.ComponentRef domain = cref;
  output String region = "interior";
protected
  String last;
algorithm
  if AbsynUtil.crefIsQual(cref) then
    last := AbsynUtil.crefLastIdent(cref);

    if listMember(last, {"interior", "left", "right"}) then
      domain := AbsynUtil.crefStripLast(cref);
      region := last;
    end if;
  end if;
end splitDomain;

function minusOne
  input Absyn.Exp exp;
  output Absyn.Exp res;
algorithm
  res := match exp
    case Absyn.INTEGER() then Absyn.INTEGER(exp.value - 1);
    else Absyn.BINARY(exp, Absyn.SUB(), Absyn.INTEGER(1));
  end match;
end minusOne;

function plusOne
  input Absyn.Exp exp;
  output Absyn.Exp res;
algorithm
  res := match exp
    case Absyn.INTEGER() then Absyn.INTEGER(exp.value + 1);
    else Absyn.BINARY(exp, Absyn.ADD(), Absyn.INTEGER(1));
  end match;
end plusOne;

function forEquation
  input Absyn.Exp start;
  input Absyn.Exp stop;
  input SCode.Equation body;
  input SCode.Equation eq;
  output SCode.Equation forEq;
protected
  SCode.Comment comment;
  SourceInfo info;
algorithm
  SCode.EQ_PDE(comment = comment, info = info) := eq;
  forEq := SCode.EQ_FOR(ITERATOR, SOME(Absyn.RANGE(start, NONE(), stop)), {body}, comment, info);
end forEquation;

function gridEquation
  input Absyn.Exp lhs;
  input Absyn.Exp rhs;
  input SCode.Equation eq;
  input GridPoint point;
  output SCode.Equation gridEq;
protected
  Absyn.Exp l, r;
  SCode.Comment comment;
  SourceInfo info;
algorithm
  SCode.EQ_PDE(comment = comment, info = info) := eq;
  (l, _) := AbsynUtil.traverseExpTopDown(lhs, discretizeExp, point);
  (r, _) := AbsynUtil.traverseExpTopDown(rhs, discretizeExp, point);
  gridEq := SCode.EQ_EQUALS(l, r, comment, info);
end gridEquation;

function hasPder
  input Absyn.Exp exp;
  output Boolean res;
algorithm
  (_, res) := AbsynUtil.traverseExp(exp, hasPderExp, false);
end hasPder;

function hasPderExp
  input output Absyn.Exp exp;
  input output Boolean res;
algorithm
  res := match exp
    case Absyn.CALL(function_ = Absyn.CREF_IDENT(name = "pder")) then true;
    else res;
  end match;
end hasPderExp;

function extrapolate
  "extrapolateField(u) => 2*u[index] - u[next]"
  input output Absyn.Exp exp;
  input output Integer dummy;
  input Absyn.Exp index;
  input Absyn.Exp next;
algorithm
  exp := match exp
    local
      String name;

    case Absyn.CALL(function_ = Absyn.CREF_IDENT(name = "extrapolateField", subscripts = {}),
                    functionArgs = Absyn.FUNCTIONARGS(args = {Absyn.CREF(Absyn.CREF_IDENT(name = name, subscripts = {}))}))
      then Absyn.BINARY(Absyn.BINARY(Absyn.INTEGER(2), Absyn.MUL(), fieldAt(name, index)),
                        Absyn.SUB(), fieldAt(name, next));

    else exp;
  end match;
end extrapolate;

function fieldAt
  input String name;
  input Absyn.Exp index;
  output Absyn.Exp exp = Absyn.CREF(Absyn.CREF_IDENT(name, {Absyn.SUBSCRIPT(index)}));
end fieldAt;

function ghostCell
  input String name;
  input Boolean left;
  output Absyn.Exp exp = Absyn.CREF(Absyn.CREF_IDENT(ghostName(name, left), {}));
end ghostCell;

function discretizeExp
  input output Absyn.Exp exp;
  input output GridPoint point;
protected
  Absyn.Exp left, right, dx;
algorithm
  exp := match exp
    local
      String name, coord;

    // The coordinate, omega.x => omega.x[i].
    case Absyn.CREF(Absyn.CREF_QUAL()) guard isCoordinate(exp.componentRef, point.domain)
      then domainMember(point.domain, "x", {Absyn.SUBSCRIPT(point.index)});

    // A field, u => u[i], or the ghost cell in a boundary condition.
    case Absyn.CREF(Absyn.CREF_IDENT(name = name, subscripts = {})) guard listMember(name, point.fields)
      then
        if point.isBoundary and point.isLeft then ghostCell(name, true)
        elseif point.isBoundary and point.isRight then ghostCell(name, false)
        else fieldAt(name, point.index);

    case Absyn.CALL(function_ = Absyn.CREF_IDENT("pder", {}),
           functionArgs = Absyn.FUNCTIONARGS(args = {Absyn.CREF(Absyn.CREF_IDENT(name, {})), Absyn.CREF(Absyn.CREF_IDENT(coord, {}))}))
      guard coord == "x"
      algorithm
        checkField(name, point);
        (left, right) := neighbours(name, point);
      then
        Absyn.BINARY(Absyn.BINARY(right, Absyn.SUB(), left), Absyn.DIV(),
                     Absyn.BINARY(Absyn.INTEGER(2), Absyn.MUL(), domainMember(point.domain, "dx")));

    case Absyn.CALL(function_ = Absyn.CREF_IDENT("pder", {}),
           functionArgs = Absyn.FUNCTIONARGS(args = {Absyn.CREF(Absyn.CREF_IDENT(name, {})),
             Absyn.CREF(Absyn.CREF_IDENT("x", {})), Absyn.CREF(Absyn.CREF_IDENT("x", {}))}))
      algorithm
        checkField(name, point);
        (left, right) := neighbours(name, point);
      then
        Absyn.BINARY(
          Absyn.BINARY(Absyn.BINARY(left, Absyn.SUB(), Absyn.BINARY(Absyn.INTEGER(2), Absyn.MUL(), fieldAt(name, point.index))),
                       Absyn.ADD(), right),
          Absyn.DIV(),
          Absyn.BINARY(domainMember(point.domain, "dx"), Absyn.POW(), Absyn.INTEGER(2)));

    case Absyn.CALL(function_ = Absyn.CREF_IDENT("pder", {}), functionArgs = Absyn.FUNCTIONARGS(args = {Absyn.CREF(), _}))
      algorithm
        Error.addSourceMessage(Error.PDEModelica_ERROR,
          {"You are differentiating with respect to variable that is not a coordinate."}, point.info);
      then
        fail();

    case Absyn.CALL(function_ = Absyn.CREF_IDENT("pder", {}))
      algorithm
        Error.addSourceMessage(Error.PDEModelica_ERROR, {"Unsupported partial derivative."}, point.info);
      then
        fail();

    else exp;
  end match;
end discretizeExp;

function isCoordinate
  input Absyn.ComponentRef cref;
  input Absyn.ComponentRef domain;
  output Boolean res = AbsynUtil.crefEqual(cref, AbsynUtil.joinCrefs(domain, Absyn.CREF_IDENT("x", {})));
end isCoordinate;

function checkField
  input String name;
  input GridPoint point;
algorithm
  if not listMember(name, point.fields) then
    Error.addSourceMessageAndFail(Error.PDEModelica_ERROR,
      {"Field variable '" + name + "' has different domain than the equation or is not a field."}, point.info);
  end if;
end checkField;

function neighbours
  "The field at the grid points to the left and right of the point, or the
   ghost cells at the boundaries."
  input String name;
  input GridPoint point;
  output Absyn.Exp left;
  output Absyn.Exp right;
algorithm
  left := if point.isLeft then ghostCell(name, true) else fieldAt(name, minusOne(point.index));
  right := if point.isRight then ghostCell(name, false) else fieldAt(name, plusOne(point.index));
end neighbours;

annotation(__OpenModelica_Interface="nf_frontend");
end NFPDEModelica;

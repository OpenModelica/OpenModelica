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

encapsulated package SCodeInstUtil
" file:        SCodeInstUtil.mo
  package:     SCodeInstUtil
  description: Utility functions for the SCode intermediate form for calling from the frontend"

import Absyn;
import SCode;

protected

import List;
import SCodeUtil;

protected function expandEnumerationSubMod
  input SCode.SubMod inSubMod;
  input Boolean inChanged;
  output SCode.SubMod outSubMod;
  output Boolean outChanged;
algorithm
  (outSubMod, outChanged) := match inSubMod
    local
      SCode.Mod mod, mod1;
      SCode.Ident ident;
    case SCode.NAMEMOD(ident=ident, mod=mod)
      algorithm
        mod1 := expandEnumerationMod(mod);
      then
        if referenceEq(mod, mod1) then (inSubMod, inChanged) else (SCode.NAMEMOD(ident, mod1), true);
    else
      (inSubMod, inChanged);
  end match;
end expandEnumerationSubMod;

public function expandEnumerationMod
  input SCode.Mod inMod;
  output SCode.Mod outMod;
protected
  SCode.Final f;
  SCode.Each e;
  SCode.Element el, el1;
  list<SCode.SubMod> submod;
  Option<Absyn.Exp> binding;
  SourceInfo info;
  Boolean changed;
  Option<String> cmt;
algorithm
  outMod := match inMod
    case SCode.REDECL(f, e, el)
      algorithm
        el1 := expandEnumerationClass(el);
      then
        if referenceEq(el, el1) then inMod else SCode.REDECL(f, e, el1);

    case SCode.MOD(f, e, submod, binding, cmt, info)
      algorithm
        (submod, changed) := List.mapFold(submod, expandEnumerationSubMod, false);
      then if changed then SCode.MOD(f, e, submod, binding, cmt, info) else inMod;

    else inMod;
  end match;
end expandEnumerationMod;

public function expandEnumerationClass
"@author: PA, adrpo
 this function expands the enumeration from a list into a class with components
 if the class is not an enumeration is kept as it is"
  input SCode.Element inElement;
  output SCode.Element outElement;
algorithm
  outElement := match inElement
    local
      SCode.Ident n;
      list<SCode.Enum> l;
      SCode.Comment cmt;
      SourceInfo info;
      SCode.Element c;
      SCode.Prefixes prefixes;
      SCode.Mod m, m1;
      Absyn.Path p;
      SCode.Visibility v;
      Option<SCode.Annotation> ann;

    case SCode.CLASS(name = n,restriction = SCode.R_TYPE(), prefixes = prefixes,
                     classDef = SCode.ENUMERATION(enumLst=l),cmt=cmt,info = info)
      algorithm
        c := expandEnumeration(n, l, prefixes, cmt, info);
      then
        c;

    case SCode.EXTENDS(baseClassPath = p, visibility = v, modifications = m, ann = ann, info = info)
      algorithm

        m1 := expandEnumerationMod(m);
      then
        if referenceEq(m, m1) then inElement else SCode.EXTENDS(p, v, m1, ann, info);

    else inElement;

  end match;
end expandEnumerationClass;

public function expandEnumeration
"author: PA
  This function takes an Ident and list of strings, and returns an enumeration class."
  input SCode.Ident n;
  input list<SCode.Enum> l;
  input SCode.Prefixes prefixes;
  input SCode.Comment cmt;
  input SourceInfo info;
  output SCode.Element outClass;
algorithm
  outClass :=
    SCode.CLASS(
     n,
     prefixes,
     SCode.NOT_ENCAPSULATED(),
     SCode.NOT_PARTIAL(),
     SCode.R_ENUMERATION(),
     makeEnumParts(l, info),
     cmt,
     info);
end expandEnumeration;

protected function makeEnumParts
  input list<SCode.Enum> inEnumLst;
  input SourceInfo info;
  output SCode.ClassDef classDef;
algorithm
  classDef := SCode.PARTS(makeEnumComponents(inEnumLst, info),{},{},{},{},{},{},NONE());
end makeEnumParts;

protected function makeEnumComponents
  "Translates a list of Enums to a list of elements of type EnumType."
  input list<SCode.Enum> inEnumLst;
  input SourceInfo info;
  output list<SCode.Element> outSCodeElementLst;
algorithm
  outSCodeElementLst := list(SCodeUtil.makeEnumType(e,info) for e in inEnumLst);
end makeEnumComponents;

annotation(__OpenModelica_Interface="frontend_inst");
end SCodeInstUtil;

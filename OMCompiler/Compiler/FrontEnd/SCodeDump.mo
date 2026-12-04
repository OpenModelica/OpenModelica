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

encapsulated package SCodeDump
" file:        SCodeDump.mo
  package:     SCodeDump
  description: SCodeDump intermediate form


  This module functions for printing SCode."

public import Absyn;
public import AbsynUtil;
public import SCode;

protected import Dump;
protected import List;
protected import SCodeDumpTpl;
protected import Tpl;


public uniontype SCodeDumpOptions
  record OPTIONS
    Boolean stripAlgorithmSections;
    Boolean stripProtectedImports;
    Boolean stripProtectedClasses;
    Boolean stripProtectedComponents;
    Boolean stripMetaRecords "The automatically generated records that change scope from uniontype to the package";
    Boolean stripGraphicalAnnotations;
    Boolean stripStringComments;
    Boolean stripExternalDecl;
    Boolean stripOutputBindings;
  end OPTIONS;
end SCodeDumpOptions;

public constant SCodeDumpOptions defaultOptions = OPTIONS(false,false,false,false,true,true,false,false,false);

function generateOptions
  input Boolean stripAlgorithmSections = false;
  input Boolean stripProtectedImports = false;
  input Boolean stripProtectedClasses = false;
  input Boolean stripProtectedComponents = false;
  input Boolean stripMetaRecords = true;
  input Boolean stripGraphicalAnnotations = true;
  input Boolean stripStringComments = false;
  input Boolean stripExternalDecl = false;
  input Boolean stripOutputBindings = false;
  output SCodeDumpOptions options;
algorithm
  options := OPTIONS(stripAlgorithmSections, stripProtectedImports, stripProtectedClasses, stripProtectedComponents, stripMetaRecords,stripGraphicalAnnotations, stripStringComments, stripExternalDecl, stripOutputBindings);
end generateOptions;

public function programStr
  input SCode.Program inProgram;
  input SCodeDumpOptions options = defaultOptions;
  output String outString;
algorithm
  outString := Tpl.tplString2(SCodeDumpTpl.dumpProgram, inProgram, options);
end programStr;

public function equationStr
  input SCode.Equation inEquation;
  input SCodeDumpOptions options = defaultOptions;
  output String outString;
algorithm
  outString := Tpl.tplString2(SCodeDumpTpl.dumpEquation, inEquation, options);
end equationStr;

public function printModStr
"Prints SCode.Mod to a string."
  input SCode.Mod inMod;
  input SCodeDumpOptions options = defaultOptions;
  output String outString;
algorithm
  outString := Tpl.tplString2(SCodeDumpTpl.dumpModifier, inMod, options);
end printModStr;

public function printCommentStr
"Prints SCode.Comment.comment to a string."
  input SCode.Comment inComment;
  input SCodeDumpOptions options = defaultOptions;
  output String outString;
algorithm
  outString := match inComment
    local Option<String> comment;
    case SCode.COMMENT(comment = comment)
      then Tpl.tplString2(SCodeDumpTpl.dumpCommentStr, comment, options);
    else "";
  end match;
end printCommentStr;

public function printAnnotationStr
"Prints SCode.Comment.annotation to a string."
  input SCode.Comment inComment;
  input SCodeDumpOptions options = defaultOptions;
  output String outString;
algorithm
  outString := match inComment
    local Option<SCode.Annotation> annotation_;
    case SCode.COMMENT(annotation_ = annotation_)
      then Tpl.tplString2(SCodeDumpTpl.dumpAnnotationOpt, annotation_, options);
    else "";
  end match;
end printAnnotationStr;

public function restrString
"Prints SCode.Restriction to a string."
  input SCode.Restriction inRestriction;
  output String outString;
algorithm
  outString := match inRestriction
    case SCode.R_CLASS() then "class";
    case SCode.R_OPTIMIZATION() then "optimization";
    case SCode.R_MODEL() then "model";
    case SCode.R_RECORD(false) then "record";
    case SCode.R_RECORD(true) then "operator record";
    case SCode.R_BLOCK() then "block";
    case SCode.R_CONNECTOR(false) then "connector";
    case SCode.R_CONNECTOR(true) then "expandable connector";
    case SCode.R_OPERATOR() then "operator";
    case SCode.R_FUNCTION()
      then match inRestriction.functionRestriction
        case SCode.FR_NORMAL_FUNCTION(purity = Absyn.FunctionPurity.PURE()) then "pure function";
        case SCode.FR_NORMAL_FUNCTION(purity = Absyn.FunctionPurity.IMPURE()) then "impure function";
        case SCode.FR_OPERATOR_FUNCTION() then "operator function";
        case SCode.FR_EXTERNAL_FUNCTION(purity = Absyn.FunctionPurity.PURE()) then "pure external function";
        case SCode.FR_EXTERNAL_FUNCTION(purity = Absyn.FunctionPurity.IMPURE()) then "impure external function";
        case SCode.FR_RECORD_CONSTRUCTOR() then "record constructor";
        case SCode.FR_PARALLEL_FUNCTION() then "parallel function";
        case SCode.FR_KERNEL_FUNCTION() then "kernel function";
        else "function";
      end match;
    case SCode.R_TYPE() then "type";
    case SCode.R_PACKAGE() then "package";
    case SCode.R_ENUMERATION() then "enumeration";
    case SCode.R_METARECORD() then "metarecord " + AbsynUtil.pathString(inRestriction.name);
    case SCode.R_UNIONTYPE() then "uniontype";
    // predefined types
    case SCode.R_PREDEFINED_INTEGER() then "Integer";
    case SCode.R_PREDEFINED_REAL() then "Real";
    case SCode.R_PREDEFINED_STRING() then "String";
    case SCode.R_PREDEFINED_BOOLEAN() then "Boolean";
    // BTH
    case SCode.R_PREDEFINED_CLOCK() then "Clock";
    case SCode.R_PREDEFINED_ENUMERATION() then "enumeration";
  end match;
end restrString;

public function restrictionStringPP
  "Translates a SCode.Restriction to a String."
  input SCode.Restriction inRestriction;
  output String outString;
algorithm
  outString := Tpl.tplString(SCodeDumpTpl.dumpRestriction, inRestriction);
end restrictionStringPP;

protected constant String noEachStr = "";

public function unparseElementStr
"Print SCode.Element to a string."
  input SCode.Element inElement;
  input SCodeDumpOptions options = defaultOptions;
  output String outString;
algorithm
  outString := Tpl.tplString3(SCodeDumpTpl.dumpElement, inElement, noEachStr, options);
end unparseElementStr;

public function variabilityString
"Print Variability to a string."
  input SCode.Variability inVariability;
  output String outString;
algorithm
  outString := match inVariability
    case SCode.VAR() then "VAR";
    case SCode.DISCRETE() then "DISCRETE";
    case SCode.PARAM() then "PARAM";
    case SCode.CONST() then "CONST";
  end match;
end variabilityString;

public function parallelismString
"Print parallelism to a string."
  input SCode.Parallelism inParallelism;
  output String outString;
algorithm
  outString := match inParallelism
    case SCode.PARGLOBAL() then "PARGLOBAL";
    case SCode.PARLOCAL() then "PARLOCAL";
    case SCode.NON_PARALLEL() then "NON_PARALLEL";
  end match;
end parallelismString;

public function unparseVariability
"Print Variability to a string."
  input SCode.Variability inVariability;
  output String outString;
algorithm
  outString := match inVariability
    case SCode.VAR() then "";
    case SCode.DISCRETE() then "discrete";
    case SCode.PARAM() then "parameter";
    case SCode.CONST() then "constant";
  end match;
end unparseVariability;

public function connectorTypeStr
  input SCode.ConnectorType inConnectorType;
  output String str;
algorithm
  str := match inConnectorType
    case SCode.POTENTIAL() then "";
    case SCode.FLOW() then "flow";
    case SCode.STREAM() then "stream";
  end match;
end connectorTypeStr;

public function visibilityStr
  input SCode.Visibility inVisibility;
  output String str;
algorithm
  str := match inVisibility
    case SCode.PUBLIC() then "public ";
    case SCode.PROTECTED() then "protected ";
  end match;
end visibilityStr;

public function finalStr
  input SCode.Final inFinal;
  output String str;
algorithm
  str := match inFinal
    case SCode.FINAL() then "final ";
    case SCode.NOT_FINAL() then "";
  end match;
end finalStr;

public function filterElements
  input list<SCode.Element> elements;
  input SCodeDumpOptions options;
  output list<SCode.Element> outElements;
algorithm
  outElements := List.select1(elements,filterElement,options);
end filterElements;

protected function filterElement
  input SCode.Element element;
  input SCodeDumpOptions options;
  output Boolean b;
algorithm
  b := match (element,options)
    case (SCode.IMPORT(visibility=SCode.PROTECTED()),OPTIONS(stripProtectedImports=true)) then false;
    case (SCode.CLASS(prefixes=SCode.PREFIXES(visibility=SCode.PROTECTED())),OPTIONS(stripProtectedClasses=true)) then false;
    case (SCode.COMPONENT(prefixes=SCode.PREFIXES(visibility=SCode.PROTECTED())),OPTIONS(stripProtectedComponents=true)) then false;
    case (SCode.CLASS(restriction=SCode.R_METARECORD(moved = true)),OPTIONS(stripMetaRecords=true)) then false;
    else true;
  end match;
end filterElement;

annotation(__OpenModelica_Interface="frontend_dump");
end SCodeDump;

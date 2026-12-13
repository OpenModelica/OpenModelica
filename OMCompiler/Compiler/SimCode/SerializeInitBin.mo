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

encapsulated package SerializeInitBin
"Writes <prefix>_init.bin, the model's variables and default experiment read
 by the simulation runtimes, FMUs and OMEdit. The format is described in
 SimulationRuntime/c/util/omc_init_bin.h."

import SimCode;
import SimCodeVar;

protected
import Absyn;
import AbsynUtil;
import ComponentReferenceBasics;
import BackendDAE;
import BackendDAE.VarKind;
import ClassInf;
import DAE;
import DAE.{Exp,Type};
import DAEUtil;
import Error;
import Expression;
import ExpressionBasics;
import File;
import List;
import Settings;
import SimCode.{SimulationSettings,VarInfo};
import SimCodeCodegenUtil;
import SimCodeFunction;
import SimCodeVar.{AliasVariable,Causality,SimVar};
import Types;
import TypesDump;
import UnorderedMap;
import UnorderedSet;
import Util;
import Vector;

constant Integer VERSION = 3;
constant Integer SECTION_STRINGS = 1;
constant Integer SECTION_MODEL = 2;
constant Integer SECTION_EXPERIMENT = 3;
constant Integer SECTION_ENUMERATIONS = 4;
constant Integer SECTION_LITERALS = 5;
constant Integer SECTION_KINDS = 6;
constant Integer SECTION_NAMES = 7;
constant Integer SECTION_FILES = 8;
constant Integer SECTION_POSITIONS = 9;
constant Integer SECTION_POSITION_TABLE = 10;
constant Integer SECTION_REALS = 11;
constant Integer SECTION_INTEGERS = 12;
constant Integer SECTION_TEXTS = 13;
constant Integer SECTION_TEXT_TABLE = 14;
constant Integer SECTION_ALIASES = 15;
constant Integer SECTION_INPUTS = 16;
constant Integer SECTION_JACOBIANS = 17;
constant Integer SECTION_INDICES = 18;
constant Integer SECTION_NONLINEAR_SYSTEMS = 19;
constant Integer SECTION_LINEAR_SYSTEMS = 20;
constant Integer SECTION_ZERO_CROSSINGS = 21;
constant Integer SECTION_RELATIONS = 22;
constant Integer SECTION_EQUATIONS = 23;
constant Integer SECTION_EQUATION_REFS = 24;
constant Integer SECTION_FUNCTIONS = 25;
constant Integer NUM_SECTIONS = 25;
constant Integer MODEL_SIZE = 148;
constant Integer EXPERIMENT_SIZE = 44;

constant Integer BASE_REAL = 0;
constant Integer BASE_INTEGER = 1;
constant Integer BASE_BOOLEAN = 2;
constant Integer BASE_STRING = 3;
constant Integer BASE_ENUMERATION = 4;
constant Integer BASE_EXTERNAL_OBJECT = 5;

constant Integer FLAG_DISCRETE = 1;
constant Integer FLAG_VALUE_CHANGEABLE = 2;
constant Integer FLAG_PROTECTED = 4;
constant Integer FLAG_ENCRYPTED = 8;
constant Integer FLAG_INIT_NONLINEAR = 16;
constant Integer FLAG_FIXED = 32;
constant Integer FLAG_RELATIVE_QUANTITY = 64;
constant Integer FLAG_FILE_WRITABLE = 128;
constant Integer FLAG_ARRAY = 256;
constant Integer FLAG_USE_NOMINAL = 512;
constant Integer FLAG_START_FROM_EQUATION = 1024;

uniontype Position
  record POSITION
    Integer file, startLine, startColumn, endLine, endColumn;
  end POSITION;
end Position;

uniontype Texts
  record TEXTS
    String description, unit, displayUnit, declaredType;
  end TEXTS;
end Texts;

uniontype Columns
  "The contents of the sections. The vectors and maps are changed in place."
  record COLUMNS
    UnorderedMap<String, Integer> stringOffsets;
    Vector<String> strings;
    array<Integer> sizes "strings, names, last position, last text, last file";
    array<SourceInfo> lastInfo "of the last position";
    array<String> lastTexts "of the last text: description, unit, displayUnit, declaredType";
    array<String> lastFileName;
    Boolean needIndexOfName "alias variables and the equations use indexOfName";
    Vector<Integer> kindsLow, kindsHigh;
    Vector<String> names;
    UnorderedMap<String, Integer> fileIds;
    Vector<Integer> files;
    UnorderedMap<Position, Integer> positionIds;
    Vector<Integer> positions;
    Vector<Integer> positionTable "five per entry";
    Vector<Real> reals;
    Vector<Integer> integers;
    UnorderedMap<Texts, Integer> textIds;
    Vector<Integer> texts;
    Vector<Integer> textTable "four per entry";
    Vector<Integer> aliases;
    Vector<Integer> inputs "two per input";
    Vector<Integer> enumerations "three per enumeration";
    Vector<Integer> literals;
    UnorderedMap<DAE.ComponentRef, Integer> indexOfName;
    Vector<Integer> jacobians "nine per Jacobian";
    Vector<Integer> indices "what the following sections point into";
    Vector<Integer> nonlinearSystems "ten per system";
    Vector<Integer> linearSystems "nine per system";
    Vector<Integer> zeroCrossings "three per zero crossing";
    Vector<Integer> relations;
    Vector<Integer> equations "five per equation";
    Vector<Integer> equationRefs;
    Vector<Integer> functions;
  end COLUMNS;
end Columns;

public

function write
  input SimCode.SimCode simCode;
  input String guid;
  input Boolean fmu = false "only what an FMU reads, for its resources/<prefix>_init.bin";
  input String fileName = "" "<prefix>_init.bin if empty";
  input Option<SimCode.SimCode> equationsOf = NONE() "the code whose equations the Rust runtime's table describes";
protected
  Columns c;
  list<Integer> modelFields, experiment;
  array<Integer> offsets = arrayCreate(NUM_SECTIONS, 0), sizes = arrayCreate(NUM_SECTIONS, 0),
                 widths = arrayCreate(NUM_SECTIONS, 0);
  list<Integer> sections = {};
  Integer offset, positionWidth, narrowPositions, textWidth;
  UnorderedSet<String> names;
  File.File file = File.File();
  SimulationSettings s;
algorithm
  SOME(s) := simCode.simulationSettingsOpt;
  c := COLUMNS(UnorderedMap.new<Integer>(stringHashDjb2, stringEq), Vector.new<String>(), arrayCreate(5, -1),
               arrayCreate(1, Absyn.dummyInfo), arrayCreate(4, ""), arrayCreate(1, ""),
               isSome(equationsOf) or (not fmu and hasAliases(simCode.modelInfo.vars)),
               Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<String>(),
               UnorderedMap.new<Integer>(stringHashDjb2, stringEq), Vector.new<Integer>(),
               UnorderedMap.new<Integer>(positionHash, positionEq), Vector.new<Integer>(), Vector.new<Integer>(),
               Vector.new<Real>(), Vector.new<Integer>(),
               UnorderedMap.new<Integer>(textsHash, textsEq), Vector.new<Integer>(), Vector.new<Integer>(),
               Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<Integer>(),
               UnorderedMap.new<Integer>(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual),
               Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<Integer>(),
               Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<Integer>(), Vector.new<Integer>(),
               Vector.new<Integer>());
  arrayUpdate(c.sizes, 1, 0);
  arrayUpdate(c.sizes, 2, 0);
  internString("", c);
  modelFields := modelRecord(simCode, guid, fmu, c);
  if not fmu then
    enumerations(SimCodeCodegenUtil.getEnumerationTypes(simCode.modelInfo.vars), c);
  end if;
  variables(simCode.modelInfo.vars, fmu, c);
  names := jacobians(simCode.jacobianMatrices, c);
  nonlinearSystems(simCode.modelInfo.nonLinearSystems, simCode, names, c);
  linearSystems(simCode.modelInfo.linearSystems, simCode, c);
  zeroCrossings(simCode.zeroCrossings, c.zeroCrossings, true, c);
  zeroCrossings(simCode.relations, c.relations, false, c);
  if isSome(equationsOf) then
    equationTable(Util.getOption(equationsOf), c);
  end if;
  experiment := list(internString(str, c) for str in {s.method, s.outputFormat, s.variableFilter});

  positionWidth := if Vector.size(c.positionTable) < 5*65536 then 2 else 4;
  narrowPositions := if Vector.all(c.positionTable, isU16) then 10 else 20;
  textWidth := if Vector.size(c.textTable) < 4*65536 then 2 else 4;
  sizes[SECTION_MODEL] := MODEL_SIZE;
  sizes[SECTION_EXPERIMENT] := EXPERIMENT_SIZE;
  sizes[SECTION_ENUMERATIONS] := 4*Vector.size(c.enumerations);
  sizes[SECTION_LITERALS] := 4*Vector.size(c.literals);
  sizes[SECTION_KINDS] := 4*Vector.size(c.kindsLow);
  sizes[SECTION_POSITIONS] := positionWidth*Vector.size(c.positions);
  sizes[SECTION_TEXTS] := textWidth*Vector.size(c.texts);
  sizes[SECTION_ALIASES] := 4*Vector.size(c.aliases);
  sizes[SECTION_INPUTS] := 4*Vector.size(c.inputs);
  sizes[SECTION_FILES] := 4*Vector.size(c.files);
  sizes[SECTION_POSITION_TABLE] := intDiv(narrowPositions*Vector.size(c.positionTable), 5);
  sizes[SECTION_TEXT_TABLE] := 4*Vector.size(c.textTable);
  sizes[SECTION_REALS] := 8*Vector.size(c.reals);
  sizes[SECTION_INTEGERS] := 4*Vector.size(c.integers);
  sizes[SECTION_JACOBIANS] := 4*Vector.size(c.jacobians);
  sizes[SECTION_INDICES] := 4*Vector.size(c.indices);
  sizes[SECTION_NONLINEAR_SYSTEMS] := 4*Vector.size(c.nonlinearSystems);
  sizes[SECTION_LINEAR_SYSTEMS] := 4*Vector.size(c.linearSystems);
  sizes[SECTION_ZERO_CROSSINGS] := 4*Vector.size(c.zeroCrossings);
  sizes[SECTION_RELATIONS] := 4*Vector.size(c.relations);
  sizes[SECTION_EQUATIONS] := 4*Vector.size(c.equations);
  sizes[SECTION_EQUATION_REFS] := 4*Vector.size(c.equationRefs);
  sizes[SECTION_FUNCTIONS] := 4*Vector.size(c.functions);
  sizes[SECTION_NAMES] := c.sizes[2];
  sizes[SECTION_STRINGS] := c.sizes[1];
  widths[SECTION_MODEL] := MODEL_SIZE;
  widths[SECTION_EXPERIMENT] := EXPERIMENT_SIZE;
  widths[SECTION_ENUMERATIONS] := 12;
  widths[SECTION_LITERALS] := 4;
  widths[SECTION_KINDS] := 4;
  widths[SECTION_POSITIONS] := positionWidth;
  widths[SECTION_TEXTS] := textWidth;
  widths[SECTION_ALIASES] := 4;
  widths[SECTION_INPUTS] := 8;
  widths[SECTION_FILES] := 4;
  widths[SECTION_POSITION_TABLE] := narrowPositions;
  widths[SECTION_TEXT_TABLE] := 16;
  widths[SECTION_REALS] := 8;
  widths[SECTION_INTEGERS] := 4;
  widths[SECTION_JACOBIANS] := 36;
  widths[SECTION_INDICES] := 4;
  widths[SECTION_NONLINEAR_SYSTEMS] := 40;
  widths[SECTION_LINEAR_SYSTEMS] := 36;
  widths[SECTION_ZERO_CROSSINGS] := 12;
  widths[SECTION_RELATIONS] := 4;
  widths[SECTION_EQUATIONS] := 20;
  widths[SECTION_EQUATION_REFS] := 4;
  widths[SECTION_FUNCTIONS] := 4;
  for i in {SECTION_MODEL, SECTION_EXPERIMENT, SECTION_ENUMERATIONS, SECTION_LITERALS, SECTION_KINDS,
            SECTION_POSITIONS, SECTION_TEXTS, SECTION_ALIASES, SECTION_INPUTS, SECTION_FILES,
            SECTION_POSITION_TABLE, SECTION_TEXT_TABLE, SECTION_REALS, SECTION_INTEGERS, SECTION_JACOBIANS,
            SECTION_INDICES, SECTION_NONLINEAR_SYSTEMS, SECTION_LINEAR_SYSTEMS, SECTION_ZERO_CROSSINGS,
            SECTION_RELATIONS, SECTION_EQUATIONS, SECTION_EQUATION_REFS, SECTION_FUNCTIONS,
            SECTION_NAMES, SECTION_STRINGS} loop
    if sizes[i] > 0 then
      sections := i :: sections;
    end if;
  end for;
  sections := listReverse(sections);
  offset := align8(8 + 12*listLength(sections));
  for i in sections loop
    offsets[i] := offset;
    offset := align8(offset + sizes[i]);
  end for;

  File.open(file, if fileName == "" then simCode.fileNamePrefix + "_init.bin" else fileName, File.Mode.Write);
  File.write(file, "OMCI");
  File.writeBinaryInteger(file, VERSION, 2);
  File.writeBinaryInteger(file, listLength(sections), 2);
  for i in sections loop
    File.writeBinaryInteger(file, i, 2);
    File.writeBinaryInteger(file, widths[i], 2);
    File.writeBinaryInteger(file, offsets[i], 4);
    File.writeBinaryInteger(file, sizes[i], 4);
  end for;
  pad(file, 8 + 12*listLength(sections));
  for i in sections loop
    writeSection(file, i, c, modelFields, experiment, s, positionWidth, narrowPositions, textWidth);
    pad(file, sizes[i]);
  end for;
end write;

function writeReturnBool
  input SimCode.SimCode simCode;
  input String guid;
  input Option<SimCode.SimCode> equationsOf = NONE();
  output Boolean success;
algorithm
  try
    write(simCode, guid, equationsOf = equationsOf);
    success := true;
  else
    success := false;
  end try;
end writeReturnBool;

protected

function align8
  input Integer n;
  output Integer m = 8*intDiv(n + 7, 8);
end align8;

function pad
  "Pads a section of the given size to a multiple of 8 bytes."
  input File.File file;
  input Integer size;
algorithm
  for i in size+1:align8(size) loop
    File.writeBinaryInteger(file, 0, 1);
  end for;
end pad;

function writeSection
  input File.File file;
  input Integer section;
  input Columns c;
  input list<Integer> modelFields;
  input list<Integer> experiment;
  input SimulationSettings s;
  input Integer positionWidth;
  input Integer narrowPositions;
  input Integer textWidth;
algorithm
  if section == SECTION_MODEL then
    for v in modelFields loop
      File.writeBinaryInteger(file, v, 4);
    end for;
  elseif section == SECTION_EXPERIMENT then
    File.writeBinaryReal(file, s.startTime);
    File.writeBinaryReal(file, s.stopTime);
    File.writeBinaryReal(file, s.stepSize);
    File.writeBinaryReal(file, s.tolerance);
    for v in experiment loop
      File.writeBinaryInteger(file, v, 4);
    end for;
  elseif section == SECTION_KINDS then
    for i in 1:Vector.size(c.kindsLow) loop
      File.writeBinaryInteger(file, Vector.getNoBounds(c.kindsLow, i), 2);
      File.writeBinaryInteger(file, Vector.getNoBounds(c.kindsHigh, i), 2);
    end for;
  elseif section == SECTION_POSITIONS then
    writeIntegers(file, c.positions, positionWidth);
  elseif section == SECTION_TEXTS then
    writeIntegers(file, c.texts, textWidth);
  elseif section == SECTION_POSITION_TABLE then
    writeIntegers(file, c.positionTable, intDiv(narrowPositions, 5));
  elseif section == SECTION_REALS then
    for i in 1:Vector.size(c.reals) loop
      File.writeBinaryReal(file, Vector.getNoBounds(c.reals, i));
    end for;
  elseif section == SECTION_NAMES then
    writeStrings(file, c.names);
  elseif section == SECTION_STRINGS then
    writeStrings(file, c.strings);
  else
    writeIntegers(file, sectionIntegers(section, c), 4);
  end if;
end writeSection;

function sectionIntegers
  input Integer section;
  input Columns c;
  output Vector<Integer> v;
algorithm
  v := match section
    case SECTION_ENUMERATIONS then c.enumerations;
    case SECTION_LITERALS then c.literals;
    case SECTION_ALIASES then c.aliases;
    case SECTION_INPUTS then c.inputs;
    case SECTION_FILES then c.files;
    case SECTION_TEXT_TABLE then c.textTable;
    case SECTION_INTEGERS then c.integers;
    case SECTION_JACOBIANS then c.jacobians;
    case SECTION_INDICES then c.indices;
    case SECTION_NONLINEAR_SYSTEMS then c.nonlinearSystems;
    case SECTION_LINEAR_SYSTEMS then c.linearSystems;
    case SECTION_ZERO_CROSSINGS then c.zeroCrossings;
    case SECTION_RELATIONS then c.relations;
    case SECTION_EQUATIONS then c.equations;
    case SECTION_EQUATION_REFS then c.equationRefs;
    case SECTION_FUNCTIONS then c.functions;
  end match;
end sectionIntegers;

constant Integer EQ_SECTION_INITIAL = 1;
constant Integer EQ_SECTION_INITIAL_LAMBDA0 = 2;
constant Integer EQ_SECTION_REMOVED_INITIAL = 3;
constant Integer EQ_SECTION_REGULAR = 4;
constant Integer EQ_SECTION_SYNCHRONOUS = 5;
constant Integer EQ_SECTION_START = 6;
constant Integer EQ_SECTION_NOMINAL = 7;
constant Integer EQ_SECTION_MIN = 8;
constant Integer EQ_SECTION_MAX = 9;
constant Integer EQ_SECTION_PARAMETER = 10;
constant Integer EQ_SECTION_ASSERTIONS = 11;
constant Integer EQ_SECTION_RESIDUALS = 12;
constant Integer EQ_SECTION_JACOBIAN = 13;

constant Integer EQ_TAG_RESIDUAL = 1;
constant Integer EQ_TAG_ASSIGN = 2;
constant Integer EQ_TAG_TORN = 3;
constant Integer EQ_TAG_JACOBIAN = 4;
constant Integer EQ_TAG_SYSTEM = 5;
constant Integer EQ_TAG_TORN_SYSTEM = 6;
constant Integer EQ_TAG_ALGORITHM = 7;
constant Integer EQ_TAG_IF = 8;
constant Integer EQ_TAG_CONTAINER = 9;
constant Integer EQ_TAG_WHEN = 10;
constant Integer EQ_TAG_ALIAS = 11;


function equationTable
  "The equations as SerializeModelInfo describes them in _info.json, only what
   the runtime reads: section, tag, the variables they define and use."
  input SimCode.SimCode code;
  input Columns c;
protected
  Integer section;
  list<SimCode.SimEqSystem> eqs, residuals;
algorithm
  residuals := match code.daeModeData
    local
      SimCode.DaeModeData dae;
    case SOME(dae) then List.flatten(dae.daeEquations);
    else {};
  end match;
  for tpl in {
    (EQ_SECTION_INITIAL, code.initialEquations),
    (EQ_SECTION_INITIAL_LAMBDA0, code.initialEquations_lambda0),
    (EQ_SECTION_REMOVED_INITIAL, code.removedInitialEquations),
    (EQ_SECTION_REGULAR, code.allEquations),
    (EQ_SECTION_SYNCHRONOUS, SimCodeCodegenUtil.getClockedEquations(SimCodeCodegenUtil.getSubPartitions(code.clockedPartitions))),
    (EQ_SECTION_START, code.startValueEquations),
    (EQ_SECTION_NOMINAL, code.nominalValueEquations),
    (EQ_SECTION_MIN, code.minValueEquations),
    (EQ_SECTION_MAX, code.maxValueEquations),
    (EQ_SECTION_PARAMETER, code.parameterEquations),
    (EQ_SECTION_ASSERTIONS, code.algorithmAndEquationAsserts),
    (EQ_SECTION_RESIDUALS, residuals),
    (EQ_SECTION_JACOBIAN, code.jacobianEquations)
  } loop
    (section, eqs) := tpl;
    for eq in eqs loop
      equationEntries(eq, section, EQ_TAG_ASSIGN, c);
    end for;
  end for;
  for f in code.modelInfo.functions loop
    Vector.push(c.functions, internString(AbsynUtil.pathString(functionName(f), usefq = false), c));
  end for;
end equationTable;

function functionName
  input SimCodeFunction.Function fn;
  output Absyn.Path name;
algorithm
  name := match fn
    case SimCodeFunction.FUNCTION() then fn.name;
    case SimCodeFunction.PARALLEL_FUNCTION() then fn.name;
    case SimCodeFunction.KERNEL_FUNCTION() then fn.name;
    case SimCodeFunction.EXTERNAL_FUNCTION() then fn.name;
    case SimCodeFunction.RECORD_CONSTRUCTOR() then fn.name;
  end match;
end functionName;

function equationEntries
  "An equation and the equations inside it, as SerializeModelInfo.serializeEquation."
  input SimCode.SimEqSystem eq;
  input Integer section;
  input Integer assignTag;
  input Columns c;
algorithm
  () := match eq
    case SimCode.SES_RESIDUAL()
      algorithm equationEntry(eq.index, section, EQ_TAG_RESIDUAL, {}, Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_FOR_RESIDUAL()
      algorithm equationEntry(eq.index, section, EQ_TAG_RESIDUAL, {}, Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_GENERIC_RESIDUAL()
      algorithm equationEntry(eq.index, section, EQ_TAG_RESIDUAL, {}, Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_SIMPLE_ASSIGN()
      algorithm equationEntry(eq.index, section, assignTag, {eq.cref}, Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_SIMPLE_ASSIGN_CONSTRAINTS()
      algorithm equationEntry(eq.index, section, assignTag, {eq.cref}, Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_FOR_LOOP()
      algorithm equationEntry(eq.index, section, assignTag, {eq.cref}, Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_ARRAY_CALL_ASSIGN()
      algorithm equationEntry(eq.index, section, assignTag, expCrefs({eq.lhs}), Expression.extractUniqueCrefsFromExpDerPreStart(eq.exp), c);
      then ();
    case SimCode.SES_RESIZABLE_ASSIGN()
      algorithm equationEntry(eq.index, section, assignTag, {}, {}, c);
      then ();
    case SimCode.SES_GENERIC_ASSIGN()
      algorithm equationEntry(eq.index, section, assignTag, {}, {}, c);
      then ();
    case SimCode.SES_ENTWINED_ASSIGN()
      algorithm equationEntry(eq.index, section, assignTag, {}, {}, c);
      then ();
    case SimCode.SES_ALGORITHM(statements = {DAE.STMT_ASSIGN()})
      algorithm
        () := match eq.statements
          local
            DAE.Exp lhs, rhs;
          case {DAE.STMT_ASSIGN(exp1 = lhs, exp = rhs)}
            algorithm equationEntry(eq.index, section, EQ_TAG_ALGORITHM, expCrefs({lhs}), Expression.extractUniqueCrefsFromExpDerPreStart(rhs), c);
            then ();
        end match;
      then ();
    case SimCode.SES_ALGORITHM()
      algorithm equationEntry(eq.index, section, EQ_TAG_ALGORITHM, {}, {}, c);
      then ();
    case SimCode.SES_INVERSE_ALGORITHM()
      algorithm equationEntry(eq.index, section, EQ_TAG_ALGORITHM, {}, {}, c);
      then ();
    case SimCode.SES_LINEAR()
      algorithm
        linearEntries(eq.lSystem, section, c);
        if isSome(eq.alternativeTearing) then
          linearEntries(Util.getOption(eq.alternativeTearing), section, c);
        end if;
      then ();
    case SimCode.SES_NONLINEAR()
      algorithm
        nonlinearEntries(eq.nlSystem, section, c);
        if isSome(eq.alternativeTearing) then
          nonlinearEntries(Util.getOption(eq.alternativeTearing), section, c);
        end if;
      then ();
    case SimCode.SES_IFEQUATION()
      algorithm
        for branch in eq.ifbranches loop
          for e in Util.tuple22(branch) loop
            equationEntries(e, section, EQ_TAG_ASSIGN, c);
          end for;
        end for;
        for e in eq.elsebranch loop
          equationEntries(e, section, EQ_TAG_ASSIGN, c);
        end for;
        equationEntry(eq.index, section, EQ_TAG_IF, {}, {}, c);
      then ();
    case SimCode.SES_MIXED()
      algorithm
        equationEntries(eq.cont, section, EQ_TAG_ASSIGN, c);
        for e in eq.discEqs loop
          equationEntries(e, section, EQ_TAG_ASSIGN, c);
        end for;
        equationEntry(eq.index, section, EQ_TAG_CONTAINER, list(v.name for v in eq.discVars), {}, c);
      then ();
    case SimCode.SES_WHEN()
      algorithm
        whenEntry(eq.index, eq.conditions, eq.whenStmtLst, section, c);
        () := match eq.elseWhen
          local
            SimCode.SimEqSystem e;
          case SOME(e) guard SimCodeCodegenUtil.simEqSystemIndex(e) <> 0
            algorithm equationEntries(e, section, EQ_TAG_ASSIGN, c);
            then ();
          else ();
        end match;
      then ();
    case SimCode.SES_ALIAS()
      algorithm equationEntry(eq.index, section, EQ_TAG_ALIAS, {}, {}, c);
      then ();
    else
      algorithm
        Error.addInternalError("SerializeInitBin.equationEntries failed: " + anyString(eq), sourceInfo());
      then fail();
  end match;
end equationEntries;

function linearEntries
  input SimCode.LinearSystem ls;
  input Integer section;
  input Columns c;
algorithm
  for e in ls.residual loop
    equationEntries(e, section, if ls.tornSystem then EQ_TAG_TORN else EQ_TAG_ASSIGN, c);
  end for;
  for e in jacobianEquations(ls.jacobianMatrix) loop
    equationEntries(e, section, EQ_TAG_JACOBIAN, c);
  end for;
  equationEntry(ls.index, section, if ls.tornSystem then EQ_TAG_TORN_SYSTEM else EQ_TAG_SYSTEM,
                list(v.name for v in ls.vars), {}, c);
end linearEntries;

function nonlinearEntries
  input SimCode.NonlinearSystem nls;
  input Integer section;
  input Columns c;
algorithm
  for e in nls.eqs loop
    equationEntries(e, section, if nls.tornSystem then EQ_TAG_TORN else EQ_TAG_ASSIGN, c);
  end for;
  for e in jacobianEquations(nls.jacobianMatrix) loop
    equationEntries(e, section, EQ_TAG_JACOBIAN, c);
  end for;
  equationEntry(nls.index, section, if nls.tornSystem then EQ_TAG_TORN_SYSTEM else EQ_TAG_SYSTEM, nls.crefs, {}, c);
end nonlinearEntries;

function jacobianEquations
  "The column equations of a system's Jacobian, as SerializeModelInfo lists them."
  input Option<SimCode.JacobianMatrix> jac;
  output list<SimCode.SimEqSystem> eqs;
algorithm
  eqs := match jac
    local
      list<SimCode.SimEqSystem> columnEqns, constantEqns;
    case SOME(SimCode.JAC_MATRIX(columns = {SimCode.JAC_COLUMN(columnEqns = columnEqns, constantEqns = constantEqns)}))
      then listAppend(columnEqns, constantEqns);
    else {};
  end match;
end jacobianEquations;

function whenEntry
  "The variables a when-equation assigns or reinitializes, and what it reads,
   as SerializeModelInfo.serializeEquation. An assigned expression that is no
   variable is named by its text."
  input Integer index;
  input list<DAE.ComponentRef> conditions;
  input list<BackendDAE.WhenOperator> whenStmtLst;
  input Integer section;
  input Columns c;
protected
  list<DAE.Exp> defines = {};
  list<DAE.ComponentRef> uses = {};
  list<Integer> refs = {};
algorithm
  for whenOp in whenStmtLst loop
    (defines, uses) := match whenOp
      case BackendDAE.ASSIGN()
        then (whenOp.left :: defines, listAppend(uses, whenUses(conditions, whenOp.right)));
      case BackendDAE.REINIT()
        then (Expression.crefExp(whenOp.stateVar) :: defines, listAppend(uses, whenUses(conditions, whenOp.value)));
      case BackendDAE.ASSERT()
        then (defines, listAppend(uses, whenUses(Expression.extractCrefsFromExpDerPreStart(whenOp.condition), whenOp.message)));
      case BackendDAE.TERMINATE()
        then (defines, listAppend(uses, whenUses(conditions, whenOp.message)));
      case BackendDAE.NORETCALL()
        then (defines, listAppend(uses, whenUses(conditions, whenOp.exp)));
    end match;
  end for;
  for e in defines loop
    refs := (match e
      case DAE.CREF() then variableRef(e.componentRef, c);
      else stringRef(ExpressionBasics.printExpStr(e), c);
    end match) :: refs;
  end for;
  pushEquation(index, section, EQ_TAG_WHEN, refs,
               list(variableRef(cr, c) for cr in UnorderedSet.unique_list(uses, ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual)),
               c);
end whenEntry;

function whenUses
  input list<DAE.ComponentRef> conditions;
  input DAE.Exp value;
  output list<DAE.ComponentRef> uses;
algorithm
  uses := listAppend(conditions, Expression.extractCrefsFromExpDerPreStart(value));
  uses := UnorderedSet.unique_list(uses, ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);
end whenUses;

function expCrefs
  input list<DAE.Exp> exps;
  output list<DAE.ComponentRef> crefs = {};
algorithm
  for e in listReverse(exps) loop
    crefs := match e
      case DAE.CREF() then e.componentRef :: crefs;
      else crefs;
    end match;
  end for;
end expCrefs;

function equationEntry
  input Integer index;
  input Integer section;
  input Integer tag;
  input list<DAE.ComponentRef> defines;
  input list<DAE.ComponentRef> uses;
  input Columns c;
algorithm
  pushEquation(index, section, tag, list(variableRef(cr, c) for cr in defines),
               list(variableRef(cr, c) for cr in uses), c);
end equationEntry;

function pushEquation
  "{index, section + 256*tag, start of the references, defines, uses}."
  input Integer index;
  input Integer section;
  input Integer tag;
  input list<Integer> defines;
  input list<Integer> uses;
  input Columns c;
algorithm
  for v in {index, section + 256*tag, Vector.size(c.equationRefs), listLength(defines), listLength(uses)} loop
    Vector.push(c.equations, v);
  end for;
  for r in defines loop
    Vector.push(c.equationRefs, r);
  end for;
  for r in uses loop
    Vector.push(c.equationRefs, r);
  end for;
end pushEquation;

function variableRef
  "Twice the variable's position in KINDS, else stringRef of its name."
  input DAE.ComponentRef cref;
  input Columns c;
  output Integer ref;
algorithm
  ref := match UnorderedMap.get(cref, c.indexOfName)
    case SOME(ref) then 2*ref;
    else stringRef(crefString(cref), c);
  end match;
end variableRef;

function stringRef
  "Twice the offset of str in STRINGS, plus one."
  input String str;
  input Columns c;
  output Integer ref = 2*internString(str, c) + 1;
end stringRef;

function jacobians
  "The Jacobians, see jacobian. The names of those with an entry."
  input list<SimCode.JacobianMatrix> matrices;
  input Columns c;
  output UnorderedSet<String> names = UnorderedSet.new(stringHashDjb2, stringEq);
algorithm
  for jac in matrices loop
    if jacobian(jac, jac.matrixName, c) then
      UnorderedSet.add(jac.matrixName, names);
    end if;
  end for;
end jacobians;

function jacobian
  "A Jacobian: of the old backend its sparsity pattern and coloring from omc,
   for each column the start of its rows, the row indices and the color of
   each column (from 1); and its nonlinear pattern as
   generateStaticNonlinearData builds it. Nothing if it has neither."
  input SimCode.JacobianMatrix jac;
  input String name;
  input Columns c;
  output Boolean written = false;
protected
  list<tuple<Integer, list<Integer>>> pattern;
  list<list<Integer>> colors;
  array<Integer> colorOf;
  Integer start, nnz, color, nonlinearStart;
algorithm
  // A Jacobian of the new backend has its pattern in sparsityMatrix and its
  // coloring computed at runtime, so only its nonlinear pattern is here.
  (pattern, colors) := match jac.sparsityMatrix
    case SimCode.Sparsity.EMPTY()
      then if jac.isAdjoint then (jac.sparsityT, jac.coloredRows) else (jac.sparsity, jac.coloredCols);
    else ({}, {});
  end match;
  if listEmpty(pattern) and listEmpty(jac.nonlinear) then
    return;
  end if;
  if jac.isAdjoint and listEmpty(colors) and not listEmpty(pattern) then
    Error.addInternalError(getInstanceName() + ": no row coloring for the adjoint Jacobian " + name, sourceInfo());
    fail();
  end if;
  start := Vector.size(c.indices);
  nnz := 0;
  color := 0;
  if not listEmpty(pattern) then
    nnz := lengthEntries(pattern);
    pushCounts(pattern, c);
    pushEntries(pattern, c);
    colorOf := arrayCreate(listLength(pattern), 0);
    for columns in colors loop
      color := color + 1;
      for column in columns loop
        arrayUpdate(colorOf, column + 1, color);
      end for;
    end for;
    Vector.appendArray(c.indices, colorOf);
    if not jac.isAdjoint then
      color := jac.maxColorCols;
    end if;
  end if;
  nonlinearStart := Vector.size(c.indices);
  if not listEmpty(jac.nonlinear) then
    pushNonlinear(jac.nonlinear, jac.nonlinearT, c);
  end if;
  for v in {internString(name, c), listLength(pattern), nnz, color, start,
            listLength(jac.nonlinearT), listLength(jac.nonlinear), lengthEntries(jac.nonlinear), nonlinearStart} loop
    Vector.push(c.jacobians, v);
  end for;
  written := true;
end jacobian;

function pushCounts
  "The starts of the entries of each element: 0, then the running sums."
  input list<tuple<Integer, list<Integer>>> pattern;
  input Columns c;
protected
  Integer n = 0;
algorithm
  Vector.push(c.indices, n);
  for element in pattern loop
    n := n + listLength(Util.tuple22(element));
    Vector.push(c.indices, n);
  end for;
end pushCounts;

function pushEntries
  input list<tuple<Integer, list<Integer>>> pattern;
  input Columns c;
algorithm
  for element in pattern loop
    for i in Util.tuple22(element) loop
      Vector.push(c.indices, i);
    end for;
  end for;
end pushEntries;

function pushNonlinear
  "indexVar, indexEqn, columns and rows as generateStaticNonlinearData fills
   them: both index vectors from the counts of nonlinearT, the columns from
   nonlinearT, the rows from nonlinear; each as long as the runtime copies."
  input list<tuple<Integer, list<Integer>>> nonlinear;
  input list<tuple<Integer, list<Integer>>> nonlinearT;
  input Columns c;
protected
  Integer start = Vector.size(c.indices), numVars = listLength(nonlinearT);
  list<Integer> starts;
algorithm
  pushCounts(nonlinearT, c);
  starts := list(Vector.getNoBounds(c.indices, start + k) for k in 1:numVars + 1);
  pushPadded(starts, listLength(nonlinear) + 1, c);
  pushPadded(List.flatten(list(Util.tuple22(element) for element in nonlinearT)), lengthEntries(nonlinear), c);
  pushEntries(nonlinear, c);
end pushNonlinear;

function pushPadded
  "The first n values, with zeros after the end of the list."
  input list<Integer> values;
  input Integer n;
  input Columns c;
protected
  list<Integer> rest = values;
  Integer v;
algorithm
  for k in 1:n loop
    if listEmpty(rest) then
      Vector.push(c.indices, 0);
    else
      v :: rest := rest;
      Vector.push(c.indices, v);
    end if;
  end for;
end pushPadded;

function lengthEntries
  input list<tuple<Integer, list<Integer>>> pattern;
  output Integer n = 0;
algorithm
  for element in pattern loop
    n := n + listLength(Util.tuple22(element));
  end for;
end lengthEntries;

function nonlinearSystems
  "All nonlinear systems, with the systems inside them."
  input list<SimCode.SimEqSystem> eqs;
  input SimCode.SimCode simCode;
  input UnorderedSet<String> names;
  input Columns c;
algorithm
  for eq in eqs loop
    _ := match eq
      case SimCode.SES_MIXED()
        algorithm
          nonlinearSystems({eq.cont}, simCode, names, c);
        then ();
      case SimCode.SES_NONLINEAR()
        algorithm
          nonlinearSystem(eq.nlSystem, eq.nlSystem.jacobianMatrix, eq.nlSystem.index, simCode, names, c);
          // The casual set of dynamic tearing has the patterns of the strict set.
          if isSome(eq.alternativeTearing) then
            nonlinearSystem(Util.getOption(eq.alternativeTearing), eq.nlSystem.jacobianMatrix, eq.nlSystem.index,
                            simCode, names, c);
          end if;
        then ();
      else ();
    end match;
  end for;
end nonlinearSystems;

function nonlinearSystem
  "{equation index, position, name of the Jacobian with the sparsity and
   nonlinear patterns or \"\", size, flags, Jacobian index, matrix format,
   number of equations, start of the equations, start of the iteration
   variables}, see omc_init_bin.h, as generateNonLinearSystemData sets them.
   A Jacobian without an entry of its own, e.g. one without column equations,
   gets one named $NLS<index of the system it belongs to>."
  input SimCode.NonlinearSystem nls;
  input Option<SimCode.JacobianMatrix> patterns;
  input Integer patternsIndex;
  input SimCode.SimCode simCode;
  input UnorderedSet<String> names;
  input Columns c;
protected
  Option<list<Integer>> values;
  String name;
  Integer flags, jacobianIndex, equationsStart;
algorithm
  nonlinearSystems(nls.eqs, simCode, names, c);
  values := SimCodeCodegenUtil.nlsStaticVariables(nls.crefs, simCode);
  name := match patterns
    local
      SimCode.JacobianMatrix jm;
    case SOME(jm) guard UnorderedSet.contains(jm.matrixName, names) then jm.matrixName;
    case SOME(jm)
      algorithm
        name := "$NLS" + String(patternsIndex);
        if not UnorderedSet.contains(name, names) then
          if jacobian(jm, name, c) then
            UnorderedSet.add(name, names);
          end if;
        end if;
      then name;
    else "";
  end match;
  jacobianIndex := match nls.jacobianMatrix
    local
      SimCode.JacobianMatrix jm;
    case SOME(SimCode.JAC_MATRIX(columns = {})) then -1;
    case SOME(jm) then jm.jacobianIndex;
    else -1;
  end match;
  flags := (if nls.homotopySupport then 1 else 0) + (if nls.mixedSystem then 2 else 0) + (if isSome(values) then 4 else 0);
  equationsStart := Vector.size(c.indices);
  for eq in nls.eqs loop
    Vector.push(c.indices, equationIndex(eq));
  end for;
  for v in {nls.index, nls.indexNonLinearSystem, internString(name, c), listLength(nls.crefs), flags, jacobianIndex,
            matrixFormat(SimCodeCodegenUtil.nonlinearSystemMatrixFormat(nls)), listLength(nls.eqs), equationsStart,
            Vector.size(c.indices)} loop
    Vector.push(c.nonlinearSystems, v);
  end for;
  if isSome(values) then
    for v in Util.getOption(values) loop
      Vector.push(c.indices, v);
    end for;
  end if;
end nonlinearSystem;

function equationIndex
  "As the template equationIndex."
  input SimCode.SimEqSystem eq;
  output Integer index;
algorithm
  index := match eq
    case SimCode.SES_ALIAS() then eq.aliasOf;
    else SimCodeCodegenUtil.simEqSystemIndex(eq);
  end match;
end equationIndex;

function matrixFormat
  "The SOLVER_MATRIX_FORMAT of the C runtime."
  input String name;
  output Integer format = if name == "OMC_MATRIX_SPARSE" then 1 else 0;
end matrixFormat;

function linearSystems
  "All linear systems."
  input list<SimCode.SimEqSystem> eqs;
  input SimCode.SimCode simCode;
  input Columns c;
algorithm
  for eq in eqs loop
    _ := match eq
      case SimCode.SES_MIXED()
        algorithm
          linearSystems({eq.cont}, simCode, c);
        then ();
      case SimCode.SES_LINEAR()
        algorithm
          linearSystem(eq.lSystem, simCode, c);
          if isSome(eq.alternativeTearing) then
            linearSystem(Util.getOption(eq.alternativeTearing), simCode, c);
          end if;
        then ();
      else ();
    end match;
  end for;
end linearSystems;

function linearSystem
  "{equation index, position, size, number of non-zeros, matrix format,
   method, Jacobian index, number of runs, start of the runs}, as
   functionInitialLinearSystemsTemp sets them; a run is {position, array
   index, element, length, kind} of SimCodeCodegenUtil.linearSystemRuns."
  input SimCode.LinearSystem ls;
  input SimCode.SimCode simCode;
  input Columns c;
protected
  list<tuple<Integer, Integer, Integer, Integer, Integer>> runs;
  Integer method, jacobianIndex, pos, index, element, n, kind;
algorithm
  runs := SimCodeCodegenUtil.linearSystemRuns(ls.vars, simCode);
  (method, jacobianIndex) := match ls.jacobianMatrix
    local
      SimCode.JacobianMatrix jm;
    case SOME(jm) then (1, jm.jacobianIndex);
    else (0, -1);
  end match;
  for v in {ls.index, ls.indexLinearSystem, listLength(ls.vars), listLength(ls.simJac),
            matrixFormat(SimCodeCodegenUtil.linearSystemMatrixFormat(ls)), method, jacobianIndex, listLength(runs),
            Vector.size(c.indices)} loop
    Vector.push(c.linearSystems, v);
  end for;
  for run in runs loop
    (pos, index, element, n, kind) := run;
    for v in {pos, index, element, n, kind} loop
      Vector.push(c.indices, v);
    end for;
  end for;
end linearSystem;

function zeroCrossings
  "The descriptions of the zero crossings or relations, one per iteration of
   one in a for-loop; with equations, also {number of equations, start of the
   equations} each."
  input list<BackendDAE.ZeroCrossing> crossings;
  input Vector<Integer> out;
  input Boolean equations;
  input Columns c;
protected
  String desc;
  Integer n, start;
algorithm
  for zc in crossings loop
    desc := ExpressionBasics.dumpExpStr(zc.relation_, "");
    n := match zc.iter
      case SOME(iter) then BackendDAE.getSimIteratorSize(iter);
      else 1;
    end match;
    start := Vector.size(c.indices);
    if equations then
      for i in zc.occurEquLst loop
        Vector.push(c.indices, i);
      end for;
    end if;
    for k in 1:n loop
      Vector.push(out, internString(if isSome(zc.iter) then "[" + String(k) + "] " + desc else desc, c));
      if equations then
        Vector.push(out, listLength(zc.occurEquLst));
        Vector.push(out, start);
      end if;
    end for;
  end for;
end zeroCrossings;

function isU16
  input Integer i;
  output Boolean b = i >= 0 and i < 65536;
end isU16;

function writeIntegers
  input File.File file;
  input Vector<Integer> v;
  input Integer bytes;
algorithm
  for i in 1:Vector.size(v) loop
    File.writeBinaryInteger(file, Vector.getNoBounds(v, i), bytes);
  end for;
end writeIntegers;

function writeStrings
  input File.File file;
  input Vector<String> v;
algorithm
  for i in 1:Vector.size(v) loop
    File.write(file, Vector.getNoBounds(v, i));
    File.writeBinaryInteger(file, 0, 1);
  end for;
end writeStrings;

function internString
  input String str;
  input Columns c;
  output Integer offset;
algorithm
  offset := match UnorderedMap.get(str, c.stringOffsets)
    case SOME(offset) then offset;
    else
      algorithm
        offset := c.sizes[1];
        UnorderedMap.add(str, offset, c.stringOffsets);
        Vector.push(c.strings, str);
        arrayUpdate(c.sizes, 1, offset + stringLength(str) + 1);
      then offset;
  end match;
end internString;

function positionId
  "The index of the source position in POSITION_TABLE, which gets it if it is
   not there. Consecutive variables mostly have the same position."
  input SourceInfo info;
  input Columns c;
  output Integer id;
protected
  Integer file;
  Position p;
algorithm
  if referenceEq(info, c.lastInfo[1]) and c.sizes[3] >= 0 then
    id := c.sizes[3];
    return;
  end if;
  if c.sizes[5] >= 0 and info.fileName == c.lastFileName[1] then
    file := c.sizes[5];
  else
    file := match UnorderedMap.get(info.fileName, c.fileIds)
      case SOME(file) then file;
      else
        algorithm
          file := Vector.size(c.files);
          UnorderedMap.add(info.fileName, file, c.fileIds);
          Vector.push(c.files, internString(info.fileName, c));
        then file;
    end match;
    arrayUpdate(c.lastFileName, 1, info.fileName);
    arrayUpdate(c.sizes, 5, file);
  end if;
  p := POSITION(file, info.lineNumberStart, info.columnNumberStart, info.lineNumberEnd, info.columnNumberEnd);
  id := match UnorderedMap.get(p, c.positionIds)
    case SOME(id) then id;
    else
      algorithm
        id := UnorderedMap.size(c.positionIds);
        UnorderedMap.add(p, id, c.positionIds);
        for v in {p.file, p.startLine, p.startColumn, p.endLine, p.endColumn} loop
          Vector.push(c.positionTable, v);
        end for;
      then id;
  end match;
  arrayUpdate(c.lastInfo, 1, info);
  arrayUpdate(c.sizes, 3, id);
end positionId;

function positionHash
  input Position p;
  output Integer h;
protected
  constant Integer M = 33554393;
algorithm
  h := intMod(p.endLine + 31*intMod(p.endColumn, M), M);
  h := intMod(p.startColumn + 31*h, M);
  h := intMod(p.startLine + 31*h, M);
  h := intMod(p.file + 31*h, M);
end positionHash;

function positionEq
  input Position p1;
  input Position p2;
  output Boolean b = p1.startLine == p2.startLine and p1.startColumn == p2.startColumn and
                     p1.endLine == p2.endLine and p1.endColumn == p2.endColumn and p1.file == p2.file;
end positionEq;

function textId
  "The index of the texts in TEXT_TABLE, which gets them if they are not there.
   Consecutive variables mostly have the same texts."
  input String description;
  input String unit;
  input String displayUnit;
  input String declaredType;
  input Columns c;
  output Integer id;
protected
  Texts t;
algorithm
  if c.sizes[4] >= 0 and description == c.lastTexts[1] and unit == c.lastTexts[2] and
     displayUnit == c.lastTexts[3] and declaredType == c.lastTexts[4] then
    id := c.sizes[4];
    return;
  end if;
  t := TEXTS(description, unit, displayUnit, declaredType);
  id := match UnorderedMap.get(t, c.textIds)
    case SOME(id) then id;
    else
      algorithm
        id := UnorderedMap.size(c.textIds);
        UnorderedMap.add(t, id, c.textIds);
        for str in {description, unit, displayUnit, declaredType} loop
          Vector.push(c.textTable, internString(str, c));
        end for;
      then id;
  end match;
  arrayUpdate(c.lastTexts, 1, description);
  arrayUpdate(c.lastTexts, 2, unit);
  arrayUpdate(c.lastTexts, 3, displayUnit);
  arrayUpdate(c.lastTexts, 4, declaredType);
  arrayUpdate(c.sizes, 4, id);
end textId;

function textsHash
  input Texts t;
  output Integer h;
protected
  constant Integer M = 33554393;
algorithm
  h := intMod(stringHashDjb2(t.declaredType), M);
  h := intMod(intMod(stringHashDjb2(t.displayUnit), M) + 31*h, M);
  h := intMod(intMod(stringHashDjb2(t.unit), M) + 31*h, M);
  h := intMod(intMod(stringHashDjb2(t.description), M) + 31*h, M);
end textsHash;

function textsEq
  input Texts t1;
  input Texts t2;
  output Boolean b = t1.description == t2.description and t1.unit == t2.unit and
                     t1.displayUnit == t2.displayUnit and t1.declaredType == t2.declaredType;
end textsEq;

function hasAliases
  input SimCodeVar.SimVars vars;
  output Boolean b = not (listEmpty(vars.aliasVars) and listEmpty(vars.intAliasVars) and
                          listEmpty(vars.boolAliasVars) and listEmpty(vars.stringAliasVars));
end hasAliases;

function modelRecord
  "The fields of the MODEL section. An FMU has only the name and the GUID."
  input SimCode.SimCode simCode;
  input String guid;
  input Boolean fmu;
  input Columns c;
  output list<Integer> fields;
protected
  list<String> strs;
  VarInfo vi = simCode.modelInfo.varInfo;
algorithm
  strs := {AbsynUtil.pathString(simCode.modelInfo.name, usefq=false),
           AbsynUtil.pathString(simCode.modelInfo.name, delimiter="_", usefq=false),
           simCode.modelInfo.description,
           "{" + guid + "}",
           "OpenModelica Compiler " + Settings.getVersionNr(),
           dateTimeString(Util.getCurrentDateTime()),
           simCode.makefileParams.omhome};
  if fmu then
    strs := {listHead(strs), "", "", "", "", "", ""};
  end if;
  fields := list(internString(str, c) for str in strs);
  fields := listAppend(fields, {vi.numZeroCrossings, vi.numTimeEvents, vi.numInVars, vi.numOutVars,
                                vi.numExternalObjects, listLength(simCode.modelInfo.functions),
                                vi.numAlgAliasVars, vi.numIntAliasVars, vi.numBoolAliasVars, vi.numStringAliasVars,
                                vi.numDiscreteReal, vi.numRelations, vi.numMathEventFunctions, vi.numEquations,
                                vi.numMixedSystems, vi.numLinearSystems, vi.numNonLinearSystems, vi.numStateSets,
                                vi.numJacobians, vi.numOptimizeConstraints, vi.numOptimizeFinalConstraints,
                                simCode.delayedExps.maxDelayedIndex, simCode.modelInfo.nClocks,
                                simCode.modelInfo.nSpatialDistributions,
                                listLength(simCode.modelInfo.vars.sensitivityVars), vi.numSensitivityParameters,
                                vi.numSetcVars, vi.numDataReconVars, vi.numSetbVars,
                                vi.numRelatedBoundaryConditions});
end modelRecord;

function dateTimeString "YYYY-MM-DDThh:mm:ssZ"
  input Util.DateTime dt;
  output String str = intString(dt.year) + "-" + pad2(dt.mon) + "-" + pad2(dt.mday) +
                      "T" + pad2(dt.hour) + ":" + pad2(dt.min) + ":" + pad2(dt.sec) + "Z";
end dateTimeString;

function pad2
  input Integer i;
  output String str = if i < 10 then "0" + intString(i) else intString(i);
end pad2;

function enumerations
  input list<SimVar> enumerationVars "one variable per enumeration type";
  input Columns c;
protected
  Absyn.Path path;
  list<String> names;
algorithm
  for var in enumerationVars loop
    Type.T_ENUMERATION(path = path, names = names) := Types.arrayElementType(var.type_);
    Vector.push(c.enumerations, internString(AbsynUtil.pathString(path, usefq=false), c));
    Vector.push(c.enumerations, listLength(names));
    Vector.push(c.enumerations, Vector.size(c.literals));
    for n in names loop
      Vector.push(c.literals, internString(n, c));
    end for;
  end for;
end enumerations;

function variables
  "The variables in the order of the class types. An FMU has no alias and
   sensitivity variables, which shifts the value references."
  input SimCodeVar.SimVars vars;
  input Boolean fmu;
  input Columns c;
protected
  UnorderedMap<DAE.Exp, Integer> dims;
algorithm
  dims := dimensionValueReferences(vars, fmu);
  addVariables(vars.stateVars, 0, fmu, dims, c);
  addVariables(vars.derivativeVars, 1, fmu, dims, c);
  addVariables(vars.algVars, 2, fmu, dims, c);
  addVariables(vars.discreteAlgVars, 2, fmu, dims, c);
  addVariables(vars.realOptimizeConstraintsVars, 2, fmu, dims, c);
  addVariables(vars.realOptimizeFinalConstraintsVars, 2, fmu, dims, c);
  addVariables(vars.paramVars, 3, fmu, dims, c);
  addVariables(vars.aliasVars, 4, fmu, dims, c);
  addVariables(vars.intAlgVars, 5, fmu, dims, c);
  addVariables(vars.intParamVars, 6, fmu, dims, c);
  addVariables(vars.intAliasVars, 7, fmu, dims, c);
  addVariables(vars.boolAlgVars, 8, fmu, dims, c);
  addVariables(vars.boolParamVars, 9, fmu, dims, c);
  addVariables(vars.boolAliasVars, 10, fmu, dims, c);
  addVariables(vars.stringAlgVars, 11, fmu, dims, c);
  addVariables(vars.stringParamVars, 12, fmu, dims, c);
  addVariables(vars.stringAliasVars, 13, fmu, dims, c);
  addVariables(vars.sensitivityVars, 14, fmu, dims, c);
end variables;

function dimensionValueReferences
  "The value references the Integer parameters get in variables, keyed by the
   dimension they stand for: the parameter itself, and for a size parameter
   $DIM_k of a derived dimension (N-1) its start expression."
  input SimCodeVar.SimVars vars;
  input Boolean fmu;
  output UnorderedMap<DAE.Exp, Integer> dims = UnorderedMap.new<Integer>(ExpressionBasics.hashExp, ExpressionBasics.expEqual);
protected
  Integer vr;
algorithm
  vr := 1000 + listLength(vars.stateVars) + listLength(vars.derivativeVars)
    + listLength(vars.algVars) + listLength(vars.discreteAlgVars) + listLength(vars.realOptimizeConstraintsVars)
    + listLength(vars.realOptimizeFinalConstraintsVars) + listLength(vars.paramVars)
    + (if fmu then 0 else listLength(vars.aliasVars)) + listLength(vars.intAlgVars);
  for var in vars.intParamVars loop
    UnorderedMap.add(DAE.CREF(var.name, var.type_), vr, dims);
    if SimCodeCodegenUtil.isDimensionParameter(var) then
      UnorderedMap.add(Util.getOption(var.initialValue), vr, dims);
    end if;
    vr := vr + 1;
  end for;
end dimensionValueReferences;

function addVariables
  input list<SimVar> vars;
  input Integer classType;
  input Boolean fmu;
  input UnorderedMap<DAE.Exp, Integer> dims;
  input Columns c;
protected
  Boolean alias = classType == 4 or classType == 7 or classType == 10 or classType == 13;
algorithm
  if fmu and (alias or classType == 14) then
    return;
  end if;
  for var in vars loop
    addVariable(var, classType, fmu, dims, c);
  end for;
end addVariables;

function addVariable
  input SimVar var;
  input Integer classType;
  input Boolean fmu;
  input UnorderedMap<DAE.Exp, Integer> dims;
  input Columns c;
protected
  SourceInfo info = var.source.info;
  Integer index = Vector.size(c.kindsLow), baseType, alias, flags, given = 0, inputIndex;
  String name = crefString(var.name), declaredType;
  list<Integer> dimEntries;
  list<list<Real>> realValues = {};
  list<list<Integer>> intValues = {};
  list<Option<Exp>> attributes;
  list<Integer> counts = {};
  Integer bit = 1, n;
  Boolean isArray = DAEUtil.expTypeArray(var.type_);
algorithm
  (baseType, declaredType) := typeInfo(var);
  attributes := if baseType == BASE_REAL then {var.initialValue, var.minValue, var.maxValue, var.nominalValue}
                elseif baseType == BASE_INTEGER then {var.initialValue, var.minValue, var.maxValue}
                else {var.initialValue};
  for a in attributes loop
    if baseType == BASE_REAL then
      realValues := realAttribute(a) :: realValues;
      n := listLength(listHead(realValues));
    else
      intValues := intAttribute(a, baseType, c) :: intValues;
      n := listLength(listHead(intValues));
    end if;
    if n > 0 then
      given := given + bit;
      counts := n :: counts;
    end if;
    bit := 2*bit;
  end for;

  alias := match var.aliasvar
    case AliasVariable.ALIAS() then 1;
    case AliasVariable.NEGATEDALIAS() then 2;
    else 0;
  end match;
  flags := flag(var.isDiscrete, FLAG_DISCRETE) + flag(var.isValueChangeable, FLAG_VALUE_CHANGEABLE)
         + flag(var.isProtected, FLAG_PROTECTED) + flag(var.isEncrypted, FLAG_ENCRYPTED)
         + flag(var.initNonlinear, FLAG_INIT_NONLINEAR)
         + flag(var.isFixed and baseType <> BASE_EXTERNAL_OBJECT, FLAG_FIXED)
         + flag(var.relativeQuantity and baseType == BASE_REAL, FLAG_RELATIVE_QUANTITY)
         + flag(not info.isReadOnly, FLAG_FILE_WRITABLE)
         + flag(isArray, FLAG_ARRAY)
         + flag(isSome(var.nominalValue) and baseType == BASE_REAL, FLAG_USE_NOMINAL)
         + flag(var.startFromEquation, FLAG_START_FROM_EQUATION);
  Vector.push(c.kindsLow, classType + 16*baseType + 128*variability(var.varKind) + 512*causality(var.causality)
                          + 4096*alias + 16384*hideResult(var.hideResult));
  Vector.push(c.kindsHigh, flags + 4096*given);

  Vector.push(c.names, name);
  arrayUpdate(c.sizes, 2, c.sizes[2] + stringLength(name) + 1);
  if alias == 0 and c.needIndexOfName then
    UnorderedMap.tryAdd(var.name, index, c.indexOfName);
  end if;
  Vector.push(c.positions, positionId(info, c));

  if isArray then
    dimEntries := dimensions(var, dims);
    Vector.push(c.integers, intDiv(listLength(dimEntries), 2));
    for d in dimEntries loop
      Vector.push(c.integers, d);
    end for;
    for k in listReverse(counts) loop
      Vector.push(c.integers, k);
    end for;
  end if;
  for vals in listReverse(realValues) loop
    for r in vals loop
      Vector.push(c.reals, r);
    end for;
  end for;
  for vals in listReverse(intValues) loop
    for i in vals loop
      Vector.push(c.integers, i);
    end for;
  end for;

  if not fmu then
    Vector.push(c.texts, textId(var.comment, var.unit, var.displayUnit, declaredType, c));
    if alias <> 0 then
      Vector.push(c.aliases, aliasTarget(var, c));
    end if;
    inputIndex := SimCodeCodegenUtil.getInputIndex(var);
    if inputIndex >= 0 then
      Vector.push(c.inputs, index);
      Vector.push(c.inputs, inputIndex);
    end if;
  end if;
end addVariable;

function aliasTarget
  "The index of the variable an alias variable stands for, -1 for time, -2 if
   it is not there."
  input SimVar var;
  input Columns c;
  output Integer index;
protected
  DAE.ComponentRef target;
algorithm
  target := match var.aliasvar
    case AliasVariable.ALIAS(varName = target) then target;
    case AliasVariable.NEGATEDALIAS(varName = target) then target;
  end match;
  index := match target
    case DAE.CREF_IDENT(ident = "time", subscriptLst = {}) then -1;
    else UnorderedMap.getOrDefault(target, c.indexOfName, -2);
  end match;
end aliasTarget;

function typeInfo
  input SimVar var;
  output Integer baseType;
  output String declaredType = "";
algorithm
  baseType := match Types.arrayElementType(var.type_)
    local
      Absyn.Path path;
    case Type.T_REAL() then BASE_REAL;
    case Type.T_INTEGER() then BASE_INTEGER;
    case Type.T_BOOL() then BASE_BOOLEAN;
    case Type.T_STRING() then BASE_STRING;
    case Type.T_ENUMERATION(path = path)
      algorithm
        declaredType := AbsynUtil.pathString(path, usefq=false);
      then BASE_ENUMERATION;
    case Type.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ(path = path))
      algorithm
        declaredType := AbsynUtil.pathString(path);
      then BASE_EXTERNAL_OBJECT;
    else
      algorithm
        Error.addInternalError(getInstanceName() + ": " + TypesDump.unparseType(var.type_), sourceInfo());
      then fail();
  end match;
end typeInfo;

function dimensions
  "Two entries per dimension: its size, or -1, and the value reference of the
   Integer parameter that gives it, or -1."
  input SimVar var;
  input UnorderedMap<DAE.Exp, Integer> dims;
  output list<Integer> entries = {};
algorithm
  for dim in Expression.arrayDimension(var.type_) loop
    entries := match dim
      local
        Integer vr;
      case DAE.DIM_EXP() guard not Expression.isConst(dim.exp)
        algorithm
          try
            SOME(vr) := UnorderedMap.get(dim.exp, dims);
          else
            Error.addCompilerError("The dimension " + ExpressionBasics.printExpStr(dim.exp) + " of " + crefString(var.name)
              + " is neither an Integer parameter nor has a size parameter. It is not supported for resizable arrays (--resizableArrays).");
            fail();
          end try;
        then vr :: -1 :: entries;
      else -1 :: Expression.dimensionSize(dim) :: entries;
    end match;
  end for;
  entries := listReverse(entries);
end dimensions;

function realAttribute
  "The values of a literal Real attribute, none if it is not a literal."
  input Option<Exp> exp;
  output list<Real> values = {};
algorithm
  if isSome(exp) then
    try
      values := list(realValue(e) for e in literalElements(Util.getOption(exp)));
    else
    end try;
  end if;
end realAttribute;

function intAttribute
  "The values of another literal attribute; a String is its string offset."
  input Option<Exp> exp;
  input Integer baseType;
  input Columns c;
  output list<Integer> values = {};
algorithm
  if isSome(exp) then
    try
      values := if baseType == BASE_STRING
        then list(internString(stringValue(e), c) for e in literalElements(Util.getOption(exp)))
        else list(integerValue(e) for e in literalElements(Util.getOption(exp)));
    else
    end try;
  end if;
end intAttribute;

function flag
  input Boolean b;
  input Integer bit;
  output Integer i = if b then bit else 0;
end flag;

function hideResult
  input Option<Boolean> hide;
  output Integer i;
algorithm
  i := match hide
    case SOME(false) then 1;
    case SOME(true) then 2;
    else 0;
  end match;
end hideResult;

function variability
  input VarKind varKind;
  output Integer i;
algorithm
  i := match varKind
    case VarKind.DISCRETE() then 1;
    case VarKind.PARAM() then 2;
    case VarKind.CONST() then 3;
    else 0;
  end match;
end variability;

function causality
  input Option<Causality> c;
  output Integer i;
algorithm
  i := match c
    case SOME(Causality.NONECAUS()) then 1;
    case SOME(Causality.OUTPUT()) then 2;
    case SOME(Causality.INPUT()) then 3;
    case SOME(Causality.PARAMETER()) then 4;
    case SOME(Causality.CALCULATED_PARAMETER()) then 5;
    else 0;
  end match;
end causality;

function literalElements
  "The values of a literal start, min, max or nominal: one for a scalar or a
   value broadcast to all elements of an array, else one per element."
  input Exp exp;
  output list<Exp> elements;
algorithm
  elements := match exp
    local
      Integer n;
    case Exp.ICONST() then {exp};
    case Exp.RCONST() then {exp};
    case Exp.SCONST() then {exp};
    case Exp.BCONST() then {exp};
    case Exp.ENUM_LITERAL() then {exp};
    case Exp.ARRAY() guard Expression.isSimpleLiteralValue(exp, true)
      then List.flatten(list(literalElements(e) for e in exp.array));
    case Exp.REDUCTION() guard isBroadcastValue(exp.expr) then literalElements(exp.expr);
    case Exp.REDUCTION()
      algorithm
        n := List.fold(list(Expression.dimensionSize(d) for d in List.firstN(Expression.arrayDimension(exp.reductionInfo.exprType), listLength(exp.iterators))), intMul, 1);
      then List.flatten(List.fill(literalElements(exp.expr), n));
  end match;
end literalElements;

function isBroadcastValue
  input Exp exp;
  output Boolean b;
algorithm
  b := match exp
    case Exp.ARRAY() then false;
    case Exp.REDUCTION() then isBroadcastValue(exp.expr);
    else true;
  end match;
end isBroadcastValue;

function realValue
  input Exp exp;
  output Real r;
algorithm
  r := match exp
    case Exp.RCONST() then exp.real;
    case Exp.ICONST() then intReal(exp.integer);
    case Exp.ENUM_LITERAL() then intReal(exp.index);
    case Exp.BCONST() then if exp.bool then 1.0 else 0.0;
  end match;
end realValue;

function integerValue
  input Exp exp;
  output Integer i;
algorithm
  i := match exp
    case Exp.ICONST() then exp.integer;
    case Exp.ENUM_LITERAL() then exp.index;
    case Exp.BCONST() then if exp.bool then 1 else 0;
    // Toward zero, as atol read the _init.xml text.
    case Exp.RCONST() then if exp.real < 0 then -realInt(-exp.real) else realInt(exp.real);
  end match;
end integerValue;

function stringValue
  input Exp exp;
  output String s;
algorithm
  Exp.SCONST(string = s) := exp;
end stringValue;

function crefString
  "The name as the result file and -override spell it, e.g. der(a.b[1])."
  input DAE.ComponentRef cref;
  output String str = stringAppendList(listReverse(crefParts(cref, {})));
end crefString;

function crefParts
  "The pieces of crefString, reversed."
  input DAE.ComponentRef cref;
  input output list<String> parts;
algorithm
  parts := match cref
    case DAE.CREF_IDENT() then subscriptsParts(cref.subscriptLst, cref.ident :: parts);
    case DAE.CREF_QUAL(ident = DAE.derivativeNamePrefix) then ")" :: crefParts(cref.componentRef, "der(" :: parts);
    case DAE.CREF_QUAL(ident = DAE.previousNamePrefix) then ")" :: crefParts(cref.componentRef, "previous(" :: parts);
    case DAE.CREF_QUAL() then crefParts(cref.componentRef, "." :: subscriptsParts(cref.subscriptLst, cref.ident :: parts));
  end match;
end crefParts;

function subscriptsParts
  input list<DAE.Subscript> subs;
  input output list<String> parts;
protected
  Boolean first = true;
algorithm
  if listEmpty(subs) then
    return;
  end if;
  parts := "[" :: parts;
  for s in subs loop
    if not first then
      parts := "," :: parts;
    end if;
    first := false;
    parts := subscriptString(s) :: parts;
  end for;
  parts := "]" :: parts;
end subscriptsParts;

function subscriptString
  input DAE.Subscript sub;
  output String str;
algorithm
  str := match sub
    local
      Integer i;
    case DAE.WHOLEDIM() then ":";
    case DAE.SLICE(DAE.ICONST(i)) then intString(i);
    case DAE.INDEX(DAE.ICONST(i)) then intString(i);
    case DAE.WHOLE_NONEXP(DAE.ICONST(i)) then intString(i);
    case DAE.SLICE() then ExpressionBasics.printExpStr(sub.exp);
    case DAE.INDEX() then ExpressionBasics.printExpStr(sub.exp);
    case DAE.WHOLE_NONEXP() then ExpressionBasics.printExpStr(sub.exp);
  end match;
end subscriptString;


annotation(__OpenModelica_Interface="backend_tools");
end SerializeInitBin;

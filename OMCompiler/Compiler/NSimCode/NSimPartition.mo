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

encapsulated uniontype NSimPartition
"file:        NSimPartition.mo
 package:     NSimPartition
 description: This file contains the data types and functions for clocked partitions
              in simulation code phase.
"
public
  // self import
  import SimPartition = NSimPartition;

  // simcode imports
  import NSimStrongComponent.Block;
  import NSimCode.SimCodeIndices;
  import NSimVar.SimVar;

  // frontend import
  import BuiltinFuncs = NFBuiltinFuncs;
  import Call = NFCall;
  import ClockKind = NFClockKind;
  import ComponentRef = NFComponentRef;
  import Expression = NFExpression;
  import Prefixes = NFPrefixes;

  // backend imports
  import NBPartitioning.BClock;
  import NBEquation.{EquationKind, EquationAttributes, WhenStatement};
  import Evaluation = NBEvaluation;

  // import old simcode and frontend
  import DAE;
  import OldSimCode = SimCode;

  record BASE_PARTITION
    BClock baseClock;
    list<SimPartition> subPartitions;
  end BASE_PARTITION;

  record SUB_PARTITION
    list<tuple<SimVar, Boolean /*previous*/>> variables;
    list<Block> equations;
    list<Block> removedEquations;
    BClock subClock;
    Boolean holdEvents;
  end SUB_PARTITION;

  function createSubPartition
    input BClock subClock;
    input list<Block> equations;
    input list<SimVar> variables;
    input Boolean holdEvents;
    output SimPartition part;
  algorithm
    // for now assume all variables need pre()
    part := SUB_PARTITION(list((v, true) for v in variables), equations, {}, subClock, holdEvents);
  end createSubPartition;

  function createBasePartitions
    input UnorderedMap<BClock, list<SimPartition>> clock_collector;
    output list<SimPartition> baseParts = {};
    output list<Block> eventClocks = {};
    input output SimCodeIndices simCodeIndices;
  protected
    BClock baseClock;
    list<SimPartition> subClocks;
    Integer clock_idx = 1;
  algorithm
    // create all base partitions, sort the sub partitions according to their clock dependencies
    for tpl in UnorderedMap.toList(clock_collector) loop
      (baseClock, subClocks) := tpl;
      if not BClock.isInferredClock(baseClock) then
        baseParts := BASE_PARTITION(baseClock, subClocks) :: baseParts;
      end if;
    end for;

    // collect all event clocks
    for base in baseParts loop
      () := match base
        local
          ComponentRef cond;
          DAE.ElementSource source;
          Expression fire;
          WhenStatement stmt;
          EquationAttributes attr;
          Block blck;

        case BASE_PARTITION(baseClock = BClock.BASE_CLOCK(
          clock = ClockKind.EVENT_CLOCK(condition = Expression.CREF(cref = cond))))
        algorithm
          // create a no-return when equation that triggers clock fire
          // when (condition) then $_clkfire(i)
          source  := DAE.emptyElementSource;
          fire    := Expression.CALL(Call.makeTypedCall(
            fn          = NFBuiltinFuncs.CLOCK_FIRE,
            args        = {Expression.INTEGER(clock_idx)},
            variability = NFPrefixes.Variability.CONSTANT,
            purity      = NFPrefixes.Purity.PURE));
          stmt    := WhenStatement.NORETCALL(fire, source);
          attr    := EquationAttributes.default(EquationKind.EMPTY, false);
          attr.evalStages := Evaluation.EVENT_STAGES;
          blck    := Block.WHEN(simCodeIndices.equationIndex, false, {cond}, {stmt}, NONE(), source, attr);

          eventClocks := blck :: eventClocks;
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then ();
        else ();
      end match;
      clock_idx := clock_idx + 1;
    end for;
  end createBasePartitions;

  function getClock
    input SimPartition part;
    output BClock clock;
  algorithm
    clock := match part
      case BASE_PARTITION() then part.baseClock;
      case SUB_PARTITION()  then part.subClock;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for unknown partition:\n" + toString(part)});
      then fail();
    end match;
  end getClock;

  function getBlocks
    "The equations of each sub-partition."
    input list<SimPartition> parts;
    output list<list<Block>> blcks = {};
  algorithm
    for part in listReverse(parts) loop
      blcks := match part
        case BASE_PARTITION() then listAppend(getBlocks(part.subPartitions), blcks);
        case SUB_PARTITION()  then part.equations :: part.removedEquations :: blcks;
      end match;
    end for;
  end getBlocks;

  function mapShallow
    input output SimPartition part;
    input expFunc func;
    partial function expFunc
      input output Expression exp;
    end expFunc;
  algorithm
    part := match part
      case BASE_PARTITION() algorithm
        part.subPartitions := list(mapShallow(sub, func) for sub in part.subPartitions);
      then part;
      case SUB_PARTITION() algorithm
        part.equations := list(Block.mapShallow(blck, func) for blck in part.equations);
        part.removedEquations := list(Block.mapShallow(blck, func) for blck in part.removedEquations);
      then part;
      else part;
    end match;
  end mapShallow;

  function listToString
    input list<SimPartition> parts;
    input output String str = "";
    input String header = "";
  protected
    String indent = str;
  algorithm
    str := if header <> "" then StringUtil.headline_3(header) else "";
    for part in parts loop
      str := str + toString(part, indent);
    end for;
  end listToString;

  function toString
    input SimPartition part;
    input output String str = "";
  algorithm
    str := match part
      case BASE_PARTITION() then "[BASE] Partition " + BClock.toString(part.baseClock) + List.toString(part.subPartitions, function toString(str = str), List.Style.NEWLINE) + "\n";
      case SUB_PARTITION()  then str + "[SUB-] Partition " + BClock.toString(part.subClock) + List.toString(part.equations, function Block.toString(str = str), List.Style.NEWLINE);
      else "[ERR-]";
    end match;
  end toString;

  function toStringShort
    input SimPartition part;
    output String str;
  algorithm
    str := match part
      case BASE_PARTITION() then "[BASE] Partition " + BClock.toString(part.baseClock);
      case SUB_PARTITION()  then "[SUB-] Partition " + BClock.toString(part.subClock);
      else "[ERR-]";
    end match;
  end toStringShort;

  function convertBase
    input SimPartition part;
    output OldSimCode.ClockedPartition oldPart;
  algorithm
    oldPart := match part
      case BASE_PARTITION() then OldSimCode.CLOCKED_PARTITION(
        baseClock     = BClock.convertBase(part.baseClock),
        subPartitions = list(convertSub(sub) for sub in part.subPartitions));
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for non-base partition:\n" + toString(part)});
      then fail();
    end match;
  end convertBase;

  function convertSub
    input SimPartition part;
    output OldSimCode.SubPartition oldPart;
  algorithm
    oldPart := match part
      case SUB_PARTITION() then OldSimCode.SUBPARTITION(
        vars                = list(SimVar.convertTpl(tpl) for tpl in part.variables),
        equations           = list(Block.convert(blck) for blck in part.equations),
        removedEquations    = list(Block.convert(blck) for blck in part.removedEquations),
        subClock            = BClock.convertSub(part.subClock),
        holdEvents          = part.holdEvents);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for non-base partition:\n" + toString(part)});
      then fail();
    end match;
  end convertSub;

  annotation(__OpenModelica_Interface="nbackend");
end NSimPartition;
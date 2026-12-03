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

encapsulated package Memory
"The memory management of omc. Implemented by hand in Rust (Memory.rs)."

function collect
external "C" Memory_collect();
end collect;

function setMaxHeapSize
  input Real sz "To avoid the 32-bit signed limit on sizes";
external "C" Memory_setMaxHeapSize(sz);
end setMaxHeapSize;

uniontype ProfStats
  record PROFSTATS
    Integer heapsize_full, free_bytes_full, unmapped_bytes, bytes_allocd_since_gc, allocd_bytes_before_gc, non_gc_bytes, gc_no, markers_m1, bytes_reclaimed_since_gc, reclaimed_bytes_before_gc;
  end PROFSTATS;
end ProfStats;

function profStatsStr
  input ProfStats stats;
  input String head = "GC Profiling Stats: ";
  input String delimiter = "\n  ";
  output String str;
algorithm
  str := match stats
    case PROFSTATS() then
      head + delimiter +
      "heapsize_full: " + intString(stats.heapsize_full) + delimiter +
      "free_bytes_full: " + intString(stats.free_bytes_full) + delimiter +
      "unmapped_bytes: " + intString(stats.unmapped_bytes) + delimiter +
      "bytes_allocd_since_gc: " + intString(stats.bytes_allocd_since_gc) + delimiter +
      "allocd_bytes_before_gc: " + intString(stats.allocd_bytes_before_gc) + delimiter +
      "total_allocd_bytes: " + intString(stats.bytes_allocd_since_gc+stats.allocd_bytes_before_gc) + delimiter +
      "non_gc_bytes: " + intString(stats.non_gc_bytes) + delimiter +
      "gc_no: " + intString(stats.gc_no) + delimiter +
      "markers_m1: " + intString(stats.markers_m1) + delimiter +
      "bytes_reclaimed_since_gc: " + intString(stats.bytes_reclaimed_since_gc) + delimiter +
      "reclaimed_bytes_before_gc: " + intString(stats.reclaimed_bytes_before_gc);
  end match;
end profStatsStr;

function getProfStats
  output ProfStats stats;
external "C" stats=Memory_getProfStats();
end getProfStats;

annotation(__OpenModelica_Interface="util_datatypes_basic");
end Memory;

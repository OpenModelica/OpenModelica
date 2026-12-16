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

encapsulated package Global
" file:        Global.mo
  package:     Global
  description: Global contains structures that are available globally.


  The Global package contains structures that are available globally."


constant Integer recursionDepthLimit = 256;
constant Integer maxFunctionFileLength = 50;

// Thread-local roots
constant Integer instOnlyForcedFunctions = 0;
constant Integer simulationData = 0 "For simulations";
constant Integer codegenTryThrowIndex = 1;
constant Integer codegenFunctionList = 2;
constant Integer symbolTable = 3;

// Global roots start at index=9
constant Integer instHashIndex = 9;
constant Integer instNFInstCacheIndex = 10;
constant Integer instNFNodeCacheIndex = 11;
constant Integer instNFLookupCacheIndex = 12;
constant Integer builtinIndex = 13;
constant Integer builtinEnvIndex = 14;
constant Integer profilerTime1Index = 15;
constant Integer profilerTime2Index = 16;
constant Integer flagsIndex = 17;
constant Integer builtinGraphIndex = 18;
constant Integer rewriteRulesIndex = 19;
constant Integer stackoverFlowIndex = 20;
constant Integer gcProfilingIndex = 21;
constant Integer inlineHashTable = 22; // TODO: Should be a local root?
constant Integer currentInstVar = 23;
constant Integer operatorOverloadingCache = 24;
constant Integer optionSimCode = 25;
constant Integer interactiveCache = 26;
constant Integer isInStream = 27;
constant Integer MMToJLListIndex = 28;
constant Integer sharedLibraryCacheIndex = 30;
constant Integer backendInterface = 31;
constant Integer backendCevalInterface = 32;
// The FMI index -> value reference map an FMI 3.0 <ModelStructure> is written
// through (SimCodeUtil.cacheFMI3ValueReferences); live only while one is.
constant Integer fmi3ValueReferenceCache = 33;
// The value reference -> nested <Alias> members map an FMI 3.0 <ModelVariables>
// is written through (SimCodeUtil.cacheFMI3VariableAliases); same lifetime.
constant Integer fmi3VariableAliasCache = 34;
// The FMU-grade translation translateModelFMU kept, which the buildModelFMU that
// follows exports instead of translating the model again:
// SOME((simCode, FMUVersion, FMUType)). Lives until the next translation.
constant Integer fmuTranslation = 35;

// Build projects already run this session; a failed build installs nothing.
constant Integer extLibraryBuildIndex = 36;

// Simplified if-conditions of the adjacency-row traversals, one translation:
// SOME(HashTableExpToExp.HashTable). See BackendDAEUtil.simplifyIfCondCached.
constant Integer adjacencyIfCondCache = 37;

// The NF top scope of the current frontend run: list<NFInstNode.InstNode>,
// empty or a single node. Every other NF node refers to its enclosing scope
// weakly, so without this root the top scope has no owner at all.
constant Integer nfTopScope = 38;

// Every backend variable made by NBVariable.makeVarPtr. A variable and
// its own cref refer to each other, so the cref's side is weak and the run
// owns the variables until they reach `VariablePointers`.
constant Integer nbCreatedVars = 39;

// The icon annotation JSON of each class a diagram has drawn a component of,
// for the documentation generator. A diagram dumps the icon of every one of its
// components, and a library draws the same few dozen types across thousands of
// diagrams; the dump depends only on the class, since the component's own
// modifications are not applied to it. Dropped with the top scope by
// NFInstanceAPI.clearTopScopeCache.
constant Integer nfDiagramIconCache = 40;
// SOME(true) while the old uncertainty extraction (modelEquationsUC) lowers a
// model, which, like data reconciliation, must keep its uncertain=refine
// variables out of alias elimination.
constant Integer uncertaintyExtraction = 41;
// C names of the records whose members own nothing, so the generated C code
// neither retains nor releases them. Set by SimCodeFunctionUtil.setTrivialRecords.
constant Integer trivialRecords = 42;
// The variables the old backend only computes at initialization, which
// SimCodeCodegenUtil.timeEventTrigger treats like parameters:
// SOME(UnorderedSet<DAE.ComponentRef>). Set by SimCodeUtil.createSimCode.
constant Integer timeIndependentVars = 43;
// Names of the parameters translateModel makes the frontend evaluate, since a
// coefficient the backend solved an equation with is zero for their values.
constant Integer structuralParameters = 44;
// The positions of the variables of the last few Jacobians, see
// SimCodeCodegenUtil.jacobianIndexExp: list<tuple<HashTable, offsets>>.
constant Integer jacobianOffsets = 45;
// The right-hand side of each equation `v = time` or `v = x + c`, from which
// SimCodeCodegenUtil.timeEventForm finds the variables that are `time + c`:
// SOME(UnorderedMap<DAE.ComponentRef, DAE.Exp>). Set by SimCodeUtil.createSimCode.
constant Integer timeAliasVars = 46;
// SOME(UnorderedMap<String, NFScriptVariables.ScriptValue>): the variables of
// a script, see NFScriptVariables.
constant Integer nfScriptVariables = 47;

// indexes in System.tick
// ----------------------
// temp vars index
constant Integer tmpVariableIndex = 4;
// iterators generated by the compiler
constant Integer iteratorIndex = 5;
// file seq
constant Integer backendDAE_fileSequence = 20;
// jacobian name
constant Integer backendDAE_jacobianSeq = 21;
// nodeId
constant Integer fgraph_nextId = 22;
// csevar name
constant Integer backendDAE_cseIndex = 23;
// strong component index
constant Integer strongComponent_index = 24;
// class extends
constant Integer classExtends_index = 25;
// inferred clock index
constant Integer inferredClock_index = 31;
// let names made by the backend
constant Integer backendDAE_letIndex = 32;

// ----------------------

public function initialize "Called to initialize global roots (when needed)"
algorithm
  setGlobalRoot(instOnlyForcedFunctions,  NONE());
  setGlobalRoot(rewriteRulesIndex,  NONE());
  setGlobalRoot(stackoverFlowIndex, NONE());
  setGlobalRoot(inlineHashTable, NONE());
  setGlobalRoot(currentInstVar, NONE());
  setGlobalRoot(interactiveCache, NONE());
  setGlobalRoot(instNFInstCacheIndex, {});
  setGlobalRoot(instNFNodeCacheIndex, {});
  setGlobalRoot(instNFLookupCacheIndex, {});
  setGlobalRoot(sharedLibraryCacheIndex, {});
  setGlobalRoot(fmi3ValueReferenceCache, NONE());
  setGlobalRoot(fmi3VariableAliasCache, NONE());
  setGlobalRoot(fmuTranslation, NONE());
  setGlobalRoot(extLibraryBuildIndex, {});
  setGlobalRoot(adjacencyIfCondCache, NONE());
  setGlobalRoot(nfTopScope, {});
  setGlobalRoot(nbCreatedVars, {});
  setGlobalRoot(nfDiagramIconCache, NONE());
  setGlobalRoot(uncertaintyExtraction, NONE());
  setGlobalRoot(trivialRecords, {});
  setGlobalRoot(timeIndependentVars, NONE());
  setGlobalRoot(timeAliasVars, NONE());
  setGlobalRoot(structuralParameters, {});
  setGlobalRoot(jacobianOffsets, {});
  setGlobalRoot(nfScriptVariables, NONE());
end initialize;

annotation(__OpenModelica_Interface="util");
end Global;

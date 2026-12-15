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

encapsulated package SimCode
" file:        SimCode.mo
  package:     SimCode
  description: Code generation using Susan templates


  The entry points to this module are the translateModel function and the
  translateFunctions function.

  Except for the entry points, the only other public functions are those that
  can be imported and called from templates.

  The number of imported functions should be kept as low as possible. Today
  some of them are needed to generate target code from templates. More careful
  design of data structures passed to templates should reduce the number of
  imported functions needed.

  Many of the functions in this module were originally copied from the Codegen
  and SimCodegen modules.
"

// public imports
import Absyn;
import AvlTreeCRToInt;
import BackendDAE;
import DAE;
import HashTable;
import HashTableCrILst;
import HashTableCrIListArray;
import HashTableCrefSimVar;
import HpcOmSimCode;
import SimCodeFunction;
import SimCodeVar;
import UnorderedSet;

type ExtConstructor = tuple<DAE.ComponentRef, String, list<DAE.Exp>>;
type ExtDestructor = tuple<String, DAE.ComponentRef>;
type ExtAlias = tuple<DAE.ComponentRef, DAE.ComponentRef>;

type SparsityPattern = list< tuple<Integer, list<Integer>> >;
type NonlinearPattern = SparsityPattern; // same structure but different name for the sake of maintenance


uniontype Dependency
  "the dependency kind to show how a component reference occurs in an equation.
  for each dimension there has to be one dependency kind."
  record DEPENDENCY
    array<list<Integer>> skips;
    list<Boolean> kinds "true = reduced, false = regular"; // Fixme: enumerations don't seem to work for codegen
  end DEPENDENCY;
end Dependency;

uniontype SparsityRow
  record SPARSITY_ROW
    DAE.ComponentRef equation_name "only for debugging";
    list<BackendDAE.SimIterator> equation_iterators;
    list<tuple<DAE.ComponentRef, Dependency, Boolean /*true=repeated*/>> dependencies;
    list<DAE.ComponentRef> solved_crefs;
  end SPARSITY_ROW;
end SparsityRow;

uniontype Sparsity
  "the new resizable sparsity pattern for the NB"
  record SPARSITY
    list<SparsityRow> rows;
    Boolean resizable "the model has variables with resizable dimensions";
    list<list<SparsityRow>> loops "the elements of each algebraic loop as rows of themselves, see resolveLoopPairs";
  end SPARSITY;

  record EMPTY
  end EMPTY;
end Sparsity;

uniontype JacobianColumn
  record JAC_COLUMN
    list<SimEqSystem> columnEqns;       // column equations equals in size to column vars
    list<SimCodeVar.SimVar> columnVars; // all column vars, none results vars index -1, the other corresponding to rows index
    Integer numberOfResultVars;         // corresponds to the number of rows
    list<SimEqSystem> constantEqns;     // List of constant equations independent of seed variables
  end JAC_COLUMN;
end JacobianColumn;

uniontype JacobianMatrix
  record JAC_MATRIX
    list<JacobianColumn> columns;       // columns equations and variables
    list<SimCodeVar.SimVar> seedVars;   // corresponds to the number of columns
    String matrixName;                  // unique matrix name
    Sparsity sparsityMatrix;            // new backend sparsity
    SparsityPattern sparsity;
    SparsityPattern sparsityT;
    NonlinearPattern nonlinear;
    NonlinearPattern nonlinearT;
    list<list<Integer>> coloredCols;
    list<list<Integer>> coloredRows;
    Integer maxColorCols;
    Integer jacobianIndex;
    Integer partitionIndex;
    list<SimGenericCall> generic_loop_calls;
    Option<HashTableCrefSimVar.HashTable> crefsHT; // all jacobian variables
    Boolean isAdjoint; // true if this jacobian is for adjoint calculation
    Boolean isBidirectional; // true if part of a bidirectional pair
    Integer adjointJacobianIndex; // index of adjoint jacobian for bidirectional (-1 if none)
    String adjointMatrixName; // matrix name of adjoint jacobian for bidirectional
  end JAC_MATRIX;
end JacobianMatrix;

constant JacobianMatrix emptyJacobian = JAC_MATRIX({}, {}, "", Sparsity.EMPTY(),
  {}, {}, {}, {}, {}, {}, 0, -1, 0, {}, NONE(), false, false, -1, "");
constant PartitionData emptyPartitionData = PARTITIONDATA(-1,{},{},{});


uniontype SimCode
  "Root data structure containing information required for templates to
  generate simulation code for a Modelica model."
  record SIMCODE
    ModelInfo modelInfo;
    list<DAE.Exp> literals "shared literals";
    list<SimCodeFunction.RecordDeclaration> recordDecls;
    list<String> externalFunctionIncludes;
    list<SimGenericCall> generic_loop_calls;
    list<SimEqSystem> localKnownVars "state and input dependent variables, that are not inserted into any partion";
    list<SimEqSystem> allEquations;
    list<list<SimEqSystem>> odeEquations;
    list<list<SimEqSystem>> algebraicEquations;
    list<ClockedPartition> clockedPartitions;
    list<SimEqSystem> initialEquations;
    list<SimEqSystem> initialEquations_lambda0;
    list<SimEqSystem> removedInitialEquations;
    list<SimEqSystem> startValueEquations;
    list<SimEqSystem> nominalValueEquations;
    list<SimEqSystem> minValueEquations;
    list<SimEqSystem> maxValueEquations;
    list<SimEqSystem> parameterEquations;
    list<SimEqSystem> removedEquations;
    list<SimEqSystem> algorithmAndEquationAsserts;
    list<SimEqSystem> equationsForZeroCrossings;
    list<SimEqSystem> jacobianEquations;
    //list<DAE.Statement> algorithmAndEquationAsserts;
    list<StateSet> stateSets;
    list<DAE.Constraint> constraints;
    list<DAE.ClassAttributes> classAttributes;
    list<BackendDAE.ZeroCrossing> zeroCrossings;
    list<BackendDAE.ZeroCrossing> relations "only used by c runtime";
    list<BackendDAE.TimeEvent> timeEvents "only used by c runtime yet";
    list<DAE.ComponentRef> discreteModelVars;
    ExtObjInfo extObjInfo;
    SimCodeFunction.MakefileParams makefileParams;
    DelayedExpression delayedExps;
    SpatialDistributionInfo spatialInfo;
    list<JacobianMatrix> jacobianMatrices;
    Option<SimulationSettings> simulationSettingsOpt;
    String fileNamePrefix "Prefix for all enerated C files. Usually the model name with dots replaced by underscores.";
    String fullPathPrefix "Used in FMI where files are generated in a special directory";
    String fmuTargetName "Name of FMU file <fmuTargetName>.fmu";
    HpcOmSimCode.HpcOmData hpcomData;
    AvlTreeCRToInt.Tree valueReferences "Used in FMI";
    //maps each variable to an array of storage indices (with this information, arrays must not be unrolled) and a list for the array-dimensions
    //if the variable is not part of an array (if it is a scalar value), then the array has size 1
    HashTableCrIListArray.HashTable varToArrayIndexMapping;
    //*** a protected section *** not exported to SimCodeTV
    HashTableCrILst.HashTable varToIndexMapping;
    HashTableCrefToSimVar crefToSimVarHT "hidden from typeview - used by cref2simvar() for cref -> SIMVAR lookup available in templates.";
    HashTable.HashTable crefToClockIndexHT "map variables to clock indices";
    Option<BackendMapping> backendMapping;
    //FMI 2.0 data for model structure
    Option<FmiModelStructure> modelStructure;
    Option<FmiSimulationFlags> fmiSimulationFlags;
    PartitionData partitionData;
    Option<DaeModeData> daeModeData;
    Boolean scalarized;
    list<FmiFigure> fmiFigures "set by SimCodeUtil.addFMI3Figures for an FMI 3.0 export";
    ParamDeps paramDeps "set by ParamDeps.add for an FMI 2.0 or 3.0 export";
    list<Integer> timeInvariantEquations "indices of the allEquations that cannot change during the simulation (see BackendDAEUtil.markTimeVaryingEquations); odeEquations, algebraicEquations and equationsForZeroCrossings leave them out";
    Option<UnorderedSet<DAE.Exp>> checkedDivisors "divisors that a parameter equation checks, see SimCodeUtil.createDivisorChecks";
  end SIMCODE;
end SimCode;

public uniontype ClockedPartition
  record CLOCKED_PARTITION
    DAE.ClockKind baseClock;
    list<SubPartition> subPartitions;
  end CLOCKED_PARTITION;
end ClockedPartition;

public uniontype SubPartition
  record SUBPARTITION
    list<tuple<SimCodeVar.SimVar, Boolean /*previous*/>> vars;
    list<SimEqSystem> equations;
    list<SimEqSystem> removedEquations;
    BackendDAE.SubClock subClock;
    Boolean holdEvents;
  end SUBPARTITION;
end SubPartition;

public
uniontype BackendMapping
  record BACKENDMAPPING
    BackendDAE.AdjacencyMatrix m;
    BackendDAE.AdjacencyMatrixT mT;
    list<tuple<Integer,list<Integer>>> eqMapping; //indx:order <simEq,{backendEq}>
    list<tuple<Integer,Integer>> varMapping;  //<simVar,backendVar>
    array<Integer> eqMatch;  //indx:eq entry:var
    array<Integer> varMatch;  //indx:var entry:eq
    array<list<Integer>> eqTree;  // arrayIndx:eq list:required eqs
    array<list<SimCodeVar.SimVar>> simVarMapping; //indx: backendVar-idx entry: simVar-obj
  end BACKENDMAPPING;
  record NO_MAPPING
  end NO_MAPPING;
end BackendMapping;

public uniontype PartitionData
  record PARTITIONDATA
    Integer numPartitions;
    list<list<Integer>> partitions; // which equations are assigned to the partitions
    list<list<Integer>> activatorsForPartitions; // which activators can activate each partition
    list<Integer> stateToActivators; // which states belong to which activator, important if various states are gathered in one partition/activator
  end PARTITIONDATA;
end PartitionData;

uniontype DelayedExpression
  "Delayed expressions type"
  record DELAYED_EXPRESSIONS
    list<tuple<Integer, tuple<DAE.Exp, DAE.Exp, DAE.Exp>>> delayedExps;
    Integer maxDelayedIndex;
    list<tuple<DAE.Exp, tuple<DAE.Exp, DAE.Exp, DAE.Exp>, list<BackendDAE.SimIterator>>> delayedLoops "delays in for-loops, the index depends on the iterators";
  end DELAYED_EXPRESSIONS;
end DelayedExpression;

uniontype SpatialDistributionInfo
  record SPATIAL_DISTRIBUTION_INFO
    list<SpatialDistribution> spatialDistributions;
    Integer maxIndex;
  end SPATIAL_DISTRIBUTION_INFO;
end SpatialDistributionInfo;

uniontype SpatialDistribution
  record SPATIAL_DISTRIBUTION
    Integer index         "uniqueIndex";
    DAE.Exp in0           "input 0";
    DAE.Exp in1           "input 1";
    DAE.Exp pos           "current pos";
    DAE.Exp dir           "flow direction";
    DAE.Exp initPnts      "initial grid points";
    DAE.Exp initVals      "initial grid values";
    Integer initSize      "number of initial points";
    Option<DAE.Exp> condition "guard condition of the enclosing if-branch, if any";
  end SPATIAL_DISTRIBUTION;
end SpatialDistribution;

uniontype UnitDefinition "unitDefinitions for fmi modelDescription.xml"
  record UNITDEFINITION
    String name;
    BaseUnit baseUnit;
    list<DisplayUnit> displayUnits "besides the other units of the same dimensions";
  end UNITDEFINITION;
end UnitDefinition;

uniontype DisplayUnit
  record DISPLAYUNIT "value_display = factor*value_unit + offset"
    String name;
    Real factor;
    Real offset;
  end DISPLAYUNIT;
end DisplayUnit;

uniontype BaseUnit
  record BASEUNIT
    Integer s   "exponent";
    Integer m   "exponent";
    Integer kg  "exponent";
    Integer A   "exponent";
    Integer K   "exponent";
    Integer mol "exponent";
    Integer cd  "exponent";
    Integer rad "exponent";
    Real factor "prefix";
    Real offset "offset";
  end BASEUNIT;

  record NOBASEUNIT "no baseunit definition available"
  end NOBASEUNIT;
end BaseUnit;

uniontype ModelInfo "Container for metadata about a Modelica model."
  record MODELINFO
    Absyn.Path name;
    String description;
    String version;
    String author;
    String license;
    String copyright;
    String directory;
    String fileName;
    VarInfo varInfo;
    SimCodeVar.SimVars vars;
    list<SimCodeFunction.Function> functions;
    list<String> labels;
    list<String> resourcePaths "Paths of all resources used by the model. Used in FMI2 to package resources in the FMU.";
    list<Absyn.Class> sortedClasses;
    //Files files "all the files from SourceInfo and DAE.ElementSource";
    Integer nClocks;
    Integer nSubClocks;
    Integer nSpatialDistributions;
    Boolean hasLargeLinearEquationSystems; // True if model has large linear eq. systems that are crucial for performance.
    list<SimEqSystem> linearSystems;
    list<SimEqSystem> nonLinearSystems;
    list<UnitDefinition> unitDefinitions "export unitDefintion in modelDescription.xml";
    Boolean resizable "the model has variables with resizable dimensions";
  end MODELINFO;
end ModelInfo;

type Files = list<FileInfo>;

uniontype FileInfo
  "contains all the .mo files present in all SourceInfo and DAE.ElementSource.info
   of all the variables, functions, etc from SimCode that have origin info.
   it is used to generate the file information in one place and use an index
   whenever we need to refer to one file from a var or function.
   this is done so that we don't repeat long filenames everywhere."
  record FILEINFO
    String fileName "fileName where the class/component is defined in";
    Boolean isReadOnly "isReadOnly : (true|false). Should be true for libraries";
  end FILEINFO;
end FileInfo;

uniontype VarInfo "Number of variables of various types in a Modelica model."
  record VARINFO
    Integer numZeroCrossings;
    Integer numTimeEvents;
    Integer numRelations;
    Integer numMathEventFunctions;
    Integer numStateVars;
    Integer numAlgVars;
    Integer numDiscreteReal;
    Integer numIntAlgVars;
    Integer numBoolAlgVars;
    Integer numAlgAliasVars;
    Integer numIntAliasVars;
    Integer numBoolAliasVars;
    Integer numParams;
    Integer numIntParams;
    Integer numBoolParams;
    Integer numOutVars;
    Integer numInVars;
    Integer numExternalObjects;
    Integer numStringAlgVars;
    Integer numStringParamVars;
    Integer numStringAliasVars;
    Integer numEquations;
    Integer numLinearSystems;
    Integer numNonLinearSystems;
    Integer numMixedSystems;
    Integer numStateSets;
    Integer numJacobians;
    Integer numOptimizeConstraints;
    Integer numOptimizeFinalConstraints;
    Integer numSensitivityParameters;
    Integer numSetcVars;
    Integer numDataReconVars;
    Integer numRealInputVars "for fmi cs to interpolate inputs";
    Integer numSetbVars "for data reconciliation setB vars";
    Integer numRelatedBoundaryConditions "for data reconciliation count number of boundary conditions which failed the extraction algorithm";
  end VARINFO;
end VarInfo;

uniontype DaeModeConfig
  record ALL_EQUATIONS end ALL_EQUATIONS;
  record DYNAMIC_EQUATIONS end DYNAMIC_EQUATIONS;
end DaeModeConfig;

uniontype DaeModeData
  "contains data that belongs to the dae mode"
  record DAEMODEDATA
    list<list<SimEqSystem>> daeEquations "daeModel residuals equations";
    Option<JacobianMatrix> sparsityPattern "contains the sparsity pattern for the daeMode";
    list<SimCodeVar.SimVar> residualVars "variable used to calculate residuals of a DAE form, they are real";
    list<SimCodeVar.SimVar> algebraicVars;
    list<SimCodeVar.SimVar> auxiliaryVars;
    DaeModeConfig modeCreated; // indicates the mode in which
  end DAEMODEDATA;
end DaeModeData;

uniontype SimEqSystem
  "Represents a single equation or a system of equations that must be solved together."
  record SES_RESIDUAL
    Integer index;
    Integer res_index;
    DAE.Exp exp;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_RESIDUAL;

  record SES_FOR_RESIDUAL
    Integer index;
    Integer res_index;
    list<BackendDAE.SimIterator> iterators;
    DAE.Exp exp;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_FOR_RESIDUAL;

  record SES_GENERIC_RESIDUAL
    "a generic residual calling a for loop body function with an index list."
    Integer index;
    Integer res_index;
    list<Integer> scal_indices;
    list<BackendDAE.SimIterator> iterators;
    DAE.Exp exp;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_GENERIC_RESIDUAL;

  record SES_SIMPLE_ASSIGN
    Integer index;
    DAE.ComponentRef cref "left hand side of equation";
    DAE.Exp exp;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_SIMPLE_ASSIGN;

  record SES_SIMPLE_ASSIGN_CONSTRAINTS
    "Solved inner equation of (casual) tearing set (Dynamic Tearing) with constraints on the solvability"
    Integer index;
    DAE.ComponentRef cref;
    DAE.Exp exp;
    DAE.ElementSource source;
    BackendDAE.Constraints cons;
    BackendDAE.EquationAttributes eqAttr;
  end SES_SIMPLE_ASSIGN_CONSTRAINTS;

  record SES_ARRAY_CALL_ASSIGN
    Integer index;
    DAE.Exp lhs;
    DAE.Exp exp;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_ARRAY_CALL_ASSIGN;

  record SES_RESIZABLE_ASSIGN
    "a resizable assignment calling a for loop body function."
    Integer index;
    Integer call_index;
    list<BackendDAE.SimIterator> iters;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_RESIZABLE_ASSIGN;

  record SES_GENERIC_ASSIGN
    "a generic assignment calling a for loop body function with an index list."
    Integer index;
    Integer call_index;
    list<Integer> scal_indices;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_GENERIC_ASSIGN;

  record SES_ENTWINED_ASSIGN
    "entwined generic assignments calling for loop body functions with an index list and a call order."
    Integer index;
    list<Integer> call_order;
    list<SimEqSystem> single_calls;
    Integer direction "0 for a fixed call order, otherwise call_order is a period with the iterator offsets";
    list<Integer> offsets;
    list<Integer> start_shifts "per single call: its first iteration is the start of its range plus this";
    list<Integer> stop_shifts "per single call: its last iteration is the stop of its range minus this";
    list<Integer> scalar_calls "single calls of scalar slices in call order, each called before or after the call of a period entry";
    list<Integer> scalar_entries;
    list<Integer> scalar_positions "iteration value of the entry: start + position if >= 0, stop + position + 1 otherwise";
    list<Boolean> scalar_after;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_ENTWINED_ASSIGN;

  record SES_IFEQUATION
    Integer index;
    list<tuple<DAE.Exp,list<SimEqSystem>>> ifbranches;
    list<SimEqSystem> elsebranch;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_IFEQUATION;

  record SES_ALGORITHM
    Integer index;
    list<DAE.Statement> statements;
    BackendDAE.EquationAttributes eqAttr;
  end SES_ALGORITHM;

  record SES_INVERSE_ALGORITHM
    Integer index;
    list<DAE.Statement> statements;
    list<DAE.ComponentRef> knownOutputCrefs "this is a subset of output crefs of the original algorithm, which are already known";
    Boolean insideNonLinearSystem;
    BackendDAE.EquationAttributes eqAttr;
  end SES_INVERSE_ALGORITHM;

  record SES_LINEAR
    LinearSystem lSystem;
    Option<LinearSystem> alternativeTearing;
    BackendDAE.EquationAttributes eqAttr;
  end SES_LINEAR;

  record SES_NONLINEAR
    NonlinearSystem nlSystem;
    Option<NonlinearSystem> alternativeTearing;
    BackendDAE.EquationAttributes eqAttr;
  end SES_NONLINEAR;

  record SES_MIXED
    Integer index;
    SimEqSystem cont;
    list<SimCodeVar.SimVar> discVars;
    list<SimEqSystem> discEqs;
    Integer indexMixedSystem;
    BackendDAE.EquationAttributes eqAttr;
  end SES_MIXED;

  record SES_WHEN
    Integer index;
    list<DAE.ComponentRef> conditions "list of boolean variables as conditions";
    Boolean initialCall "true, if top-level branch with initial()";
    list<BackendDAE.WhenOperator> whenStmtLst;
    Option<SimEqSystem> elseWhen;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_WHEN;

  record SES_FOR_LOOP
    Integer index;
    DAE.Exp iter;
    DAE.Exp startIt;
    DAE.Exp endIt;
    DAE.ComponentRef cref;//lhs
    DAE.Exp exp;//rhs
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_FOR_LOOP;

  record SES_FOR_EQUATION
    Integer index;
    DAE.Exp iter;
    DAE.Exp startIt;
    DAE.Exp endIt;
    list<SimEqSystem> body;
    DAE.ElementSource source;
    BackendDAE.EquationAttributes eqAttr;
  end SES_FOR_EQUATION;

  record SES_ALIAS
    Integer index;
    Integer aliasOf;
  end SES_ALIAS;

end SimEqSystem;

public uniontype SimGenericCall
  record SINGLE_GENERIC_CALL
    Integer index;
    list<BackendDAE.SimIterator> iters;
    DAE.Exp lhs;
    DAE.Exp rhs;
    Boolean resizable;
  end SINGLE_GENERIC_CALL;

  record IF_GENERIC_CALL
    Integer index;
    list<BackendDAE.SimIterator> iters;
    list<SimBranch> branches;
    Boolean resizable;
  end IF_GENERIC_CALL;

  record WHEN_GENERIC_CALL
    Integer index;
    list<BackendDAE.SimIterator> iters;
    list<SimBranch> branches;
    Boolean resizable;
  end WHEN_GENERIC_CALL;
end SimGenericCall;

public uniontype SimBranch
  record SIM_BRANCH
    Option<DAE.Exp> condition;
    list<tuple<DAE.Exp, DAE.Exp>> body;
  end SIM_BRANCH;

  record SIM_BRANCH_STMT
    Option<DAE.Exp> condition;
    list<DAE.Statement> body;
  end SIM_BRANCH_STMT;
end SimBranch;

public
uniontype LinearSystem
  record LINEARSYSTEM
    Integer index;
    Boolean partOfMixed;
    Boolean tornSystem;
    list<SimCodeVar.SimVar> vars;
    list<DAE.Exp> beqs;
    list<tuple<Integer, Integer, SimEqSystem>> simJac;
    /* solver linear tearing system */
    list<SimEqSystem> residual;
    Option<JacobianMatrix> jacobianMatrix;
    list<DAE.ElementSource> sources;
    Integer indexLinearSystem;
    Integer nUnknowns "Number of variables that are solved in this system. Needed because 'crefs' only contains the iteration variables.";
    Boolean partOfJac "if TRUE then this system is part of a jacobian matrix";
  end LINEARSYSTEM;
end LinearSystem;

public
uniontype NonlinearSystem
  record NONLINEARSYSTEM
    Integer index;
    list<SimEqSystem> eqs;
    list<DAE.ComponentRef> crefs;
    Integer indexNonLinearSystem;
    Integer nUnknowns "Number of variables that are solved in this system. Needed because 'crefs' only contains the iteration variables.";
    Option<JacobianMatrix> jacobianMatrix;
    Boolean homotopySupport;
    Boolean mixedSystem;
    Boolean tornSystem;
    Option<Integer> clockIndex;
  end NONLINEARSYSTEM;
end NonlinearSystem;

uniontype StateSet
  record SES_STATESET
    Integer index;
    Integer nCandidates;
    Integer nStates;
    list<DAE.ComponentRef> states;
    list<DAE.ComponentRef> statescandidates;
    DAE.ComponentRef crA;
    JacobianMatrix jacobianMatrix;
  end SES_STATESET;
end StateSet;

uniontype ExtObjInfo
  record EXTOBJINFO
    list<SimCodeVar.SimVar> vars;
    list<ExtAlias> aliases;
  end EXTOBJINFO;
end ExtObjInfo;

uniontype SimulationSettings
  "Settings for simulation init file header."
  record SIMULATION_SETTINGS
    Real startTime;
    Real stopTime;
    Integer numberOfIntervals;
    Real stepSize;
    Real tolerance;
    String method;
    String options;
    String outputFormat;
    String variableFilter;
    String cflags;
    String simflags;
  end SIMULATION_SETTINGS;
end SimulationSettings;

/****** HashTable ComponentRef -> SimCodeVar.SimVar ******/

type Key = HashTableCrefSimVar.Key;
type Value = HashTableCrefSimVar.Value;
type HashTableCrefToSimVar = HashTableCrefSimVar.HashTable;

/* FMI 2.0 Export */
public uniontype FmiUnknown
  record FMIUNKNOWN
    Integer index;
    list<Integer> dependencies;
    list<String> dependenciesKind;
  end FMIUNKNOWN;
end FmiUnknown;

public uniontype FmiOutputs
  record FMIOUTPUTS
    list<FmiUnknown> fmiUnknownsList;
  end FMIOUTPUTS;
end FmiOutputs;

public uniontype FmiDerivatives
  record FMIDERIVATIVES
    list<FmiUnknown> fmiUnknownsList;
  end FMIDERIVATIVES;
end FmiDerivatives;

public uniontype FmiDiscreteStates
  record FMIDISCRETESTATES
    list<FmiUnknown> fmiUnknownsList;
  end FMIDISCRETESTATES;
end FmiDiscreteStates;

public uniontype FmiInitialUnknowns
  record FMIINITIALUNKNOWNS
    list<FmiUnknown> fmiUnknownsList;
    list<tuple<Integer, DAE.ComponentRef>> sortedUnknownCrefs "use the sorted crefs to get the ValueReference of unknowns";
    list<tuple<Integer, DAE.ComponentRef>> sortedknownCrefs "use the sorted crefs to get the ValueReference of knowns";
  end FMIINITIALUNKNOWNS;
end FmiInitialUnknowns;

public uniontype FmiArray "An array the FMI 3.0 modelDescription.xml lists as one variable"
  record FMIARRAY
    DAE.ComponentRef first "the SimVar of the first scalar element";
    Integer fmiIndex "of that element";
    Integer numElements;
  end FMIARRAY;
end FmiArray;

public uniontype FmiModelStructure
  record FMIMODELSTRUCTURE
    FmiOutputs fmiOutputs;
    FmiDerivatives fmiDerivatives;
    Option<JacobianMatrix> continuousPartialDerivatives;
    Option<JacobianMatrix> initialPartialDerivatives;
    Option<JacobianMatrix> adjointPartialDerivatives "Symbolic adjoint (vector-Jacobian product) Jacobian used by fmi3GetAdjointDerivative. Only ever produced by the new backend.";
    Option<JacobianMatrix> initialAdjointPartialDerivatives;
    FmiDiscreteStates fmiDiscreteStates;
    FmiInitialUnknowns fmiInitialUnknowns;
    list<FmiArray> fmiArrays;
    Boolean hasDependencies "false if the dependencies were not computed: the importer must then assume a dependency on all knowns";
  end FMIMODELSTRUCTURE;
end FmiModelStructure;

/* FMI 3.0 Terminals (terminalsAndIcons.xml) */
public uniontype FmiTerminal
  record FMI_TERMINAL
    String name             "connector instance name, e.g. bus";
    String terminalKind     "the connector type path (e.g. Modelica....Flange_a), \"\" if unknown";
    Boolean isExpandable    "true for expandable connectors (matchingRule=bus, else plug)";
    list<FmiTerminalMember> members;
  end FMI_TERMINAL;
end FmiTerminal;

public uniontype FmiTerminalMember
  record FMI_TERMINAL_MEMBER
    DAE.ComponentRef variable "exported variable cref; template formats it exactly as in modelDescription.xml (e.g. bus.a)";
    String memberName       "name within the terminal, e.g. a";
    String variableKind     "role of the member, derived from causality (input/output/...)";
  end FMI_TERMINAL_MEMBER;
end FmiTerminalMember;

public uniontype ParamDeps
  "How the parameters of an FMU depend on each other, and which variables the
   importer may set. A slot is 8 * index + type (0 Real, 1 Integer, 2 Boolean,
   3 String, 4 external object), the index counting the variables of that
   type, then the parameters."
  record PARAM_DEPS
    Boolean checked "false: the runtime neither checks writes nor updates parameters";
    list<ParamDepEq> eqs "in evaluation order; position k is mask entry k of updateTunableParameters";
    list<tuple<Integer, Integer>> settable "slot and PARAM_DEPS_* flags of each variable an importer may set";
  end PARAM_DEPS;
end ParamDeps;

public constant Integer PARAM_DEPS_INITIAL_EXACT = 1;
public constant Integer PARAM_DEPS_INITIAL_APPROX = 2;
public constant Integer PARAM_DEPS_INPUT = 4;
public constant Integer PARAM_DEPS_CONTINUOUS = 8;
public constant Integer PARAM_DEPS_TUNABLE = 16;

public uniontype ParamDepEq
  record PARAM_DEP_EQ
    Option<SimEqSystem> eq "NONE() if it is not evaluated again after initialization";
    list<Integer> uses;
    list<Integer> defines;
  end PARAM_DEP_EQ;
end ParamDepEq;

public constant ParamDeps emptyParamDeps = PARAM_DEPS(false, {}, {});

/* The Documentation(figures=...) annotation resolved against the exported
   variables; emitted by CodegenFMU3 as the OpenModelica <Figures> vendor
   annotation. See SimCodeUtil.getFMI3Figures. */
public uniontype FmiFigure
  record FMI_FIGURE
    String title;
    String group            "plot-group name, \"\" if none";
    Boolean preferred       "display automatically after simulation";
    String caption          "\"\" if none";
    list<FmiPlot> plots;
  end FMI_FIGURE;
end FmiFigure;

public uniontype FmiPlot
  record FMI_PLOT
    String title;
    list<FmiCurve> curves;
    FmiFigureAxis xAxis;
    FmiFigureAxis yAxis;
    Option<String> terminal "set when every curve's y variable is a member of this one terminal";
  end FMI_PLOT;
end FmiPlot;

public uniontype FmiCurve
  record FMI_CURVE
    Option<DAE.ComponentRef> xVariable "NONE() means simulation time; a cref is formatted like a modelDescription variable";
    DAE.ComponentRef yVariable         "resolved exported variable; formatted like a modelDescription variable";
    String legend                      "\"\" if none";
  end FMI_CURVE;
end FmiCurve;

public uniontype FmiFigureAxis
  record FMI_FIGURE_AXIS
    String label            "\"\" if none";
    String unit             "\"\" if none";
    Option<Real> min        "only when explicitly set";
    Option<Real> max        "only when explicitly set";
    Boolean logScale        "true for a logarithmic axis";
  end FMI_FIGURE_AXIS;
end FmiFigureAxis;

/* FMI 3.0 Clocks (output clocks from the model's clocked partitions) */
public uniontype FmiClock
  record FMI_CLOCK
    Integer valueReference     "globally unique value reference (clock base-type block)";
    String name                "clock name as in modelDescription.xml";
    String intervalVariability "constant | fixed | tunable | changing | countdown | triggered";
    Boolean supportsFraction   "true for rational (counter/resolution) clocks";
    String intervalDecimal     "the period for a periodic clock, or \"\" if not constant";
    String intervalCounter     "rational-clock counter, or \"\"";
    String resolution          "rational-clock resolution, or \"\"";
  end FMI_CLOCK;
end FmiClock;

public uniontype FmiSimulationFlags
  record FMI_SIMULATION_FLAGS
    list<tuple<String,String>> nameValueTuples;
  end FMI_SIMULATION_FLAGS;

  record FMI_SIMULATION_FLAGS_FILE
    String path;
  end FMI_SIMULATION_FLAGS_FILE;
end FmiSimulationFlags;

constant FmiSimulationFlags defaultFmiSimulationFlags = FMI_SIMULATION_FLAGS({("s","cvode")});

annotation(__OpenModelica_Interface="simcode_types");
end SimCode;

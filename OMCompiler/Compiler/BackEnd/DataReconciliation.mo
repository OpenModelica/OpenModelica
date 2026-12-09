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

encapsulated package DataReconciliation
" file:        dataReconciliation.mo
  package:     dataReconciliation
  description: performs the extractionAlgorithm for dataReconciliation Problem"


public import BackendDAE;
import ProgramUtil;
import Types;
public import DAE;
public import SymbolicJacobian;
public import BackendDump;
public import ExpressionDump;

protected
import BackendDAEUtil;
import BackendEquation;
import BackendVariable;
import ComponentReference;
protected import ComponentReferenceBasics;
import Expression;
import Error;
import Flags;
import DAEDump;
import List;
import Matching;
import Util;
import System;
import Settings;
import SCode;
import SymbolTable;
import Absyn;
import StringUtil;

protected type ExtAdjacencyMatrixRow = tuple<Integer,list<Integer>>;
protected type ExtAdjacencyMatrix = list<ExtAdjacencyMatrixRow>;

public constant String UNDERLINE = "==========================================================================";

public function newExtractionAlgorithm
  "runs the new simplified version of the extraction algorithm for D.1
  which returns SET-C and SET-S "
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.EqSystem currentSystem;
  BackendDAE.EquationArray outOtherEqns, outResidualEqns;
  list<BackendDAE.Equation> setC_Eq, setS_Eq, residualEquations, complexEquationList, swappedEquationList;
  BackendDAE.AdjacencyMatrix adjacencyMatrix;
  array<list<Integer>> mapEqnIncRow;
  array<Integer> mapIncRowEqn = listArray({}), match1, match2;
  list<tuple<Integer,Integer>> solvedEqsAndVarsInfo = {};
  Integer varCount, eqCount;
  list<Integer> ebltEqsLst = {}, matchedEqsLst, approximatedEquations = {}, setC, tempSetS = {}, setS, boundaryConditionEquations, bindingEquations = {};
  ExtAdjacencyMatrix sBltAdjacencyMatrix = {};
  list<BackendDAE.Var> paramVars, residualVars, unMeasuredVariables;
  BackendDAE.Jacobian simCodeJacobian;
  BackendDAE.Shared shared;
  String str, modelicaOutput, modelicaFileName, modelName, auxillaryConditionsFilename, auxillaryEquations, intermediateEquationsFilename, intermediateEquations, csvfileName;
  list<tuple<Integer, list<Integer>>> mappedEbltSetS = {};
  list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations;

  list<Integer> allVarsList, knowns = {}, boundaryConditionVars = {}, exactEquationVars = {}, extractedVarsfromSetS, boundaryConditionTaggedEquationSolvedVars, unMeasuredVariablesOfInterest = {};
  BackendDAE.Variables inputVars, outDiffVars, outOtherVars, outResidualVars;
  Integer procedureCount;
  list<tuple<String, String>> measurementcsvData;
  Boolean debug = false, status = false;

algorithm

  if Flags.isSet(Flags.DUMP_DATARECONCILIATION) then
    debug := true;
  end if ;

  {currentSystem} := inDAE.eqs;
  shared := inDAE.shared;

  print("\nModelInfo: " + shared.info.fileNamePrefix + "\n" + UNDERLINE + "\n\n");

  (currentSystem, shared) := setBoundaryConditionEquationsAndVars(currentSystem, inDAE.shared, debug);

  // run the recursive procedure until status = true
  procedureCount := 1;
  setBFailedBoundaryConditionEquations := {};
  while (not status) loop
    BackendDump.dumpVariables(currentSystem.orderedVars, "OrderedVariables");
    BackendDump.dumpEquationArray(currentSystem.orderedEqs, "OrderedEquation");
    //BackendDump.dumpVariables(shared.globalKnownVars, "GlobalKnownVars");

    allVarsList := List.intRange(BackendVariable.varsSize(currentSystem.orderedVars));
    varCount := currentSystem.orderedVars.numberOfVars;
    eqCount := BackendEquation.equationArraySize(currentSystem.orderedEqs);

    // get the adjacency matrix with the current square system
    (adjacencyMatrix, _, mapEqnIncRow, mapIncRowEqn) := BackendDAEUtil.adjacencyMatrixScalar(currentSystem, BackendDAE.NORMAL(), NONE(), BackendDAEUtil.isInitializationDAE(shared));

    // get adjacency matrix with equations and list of variables present (e.g) {(1,{2,3,4}),(2,{4,5,6})}
    sBltAdjacencyMatrix := getSBLTAdjacencyMatrix(adjacencyMatrix);

    // Perform standard matching on the square system
    (match1, match2, _, _, _) := Matching.RegularMatching(adjacencyMatrix, varCount, eqCount);

    BackendDump.dumpMatching(match1);

    // get list of solved Vars and equations
    (solvedEqsAndVarsInfo, matchedEqsLst) := getSolvedEquationAndVarsInfo(match1);

    // get the binding equation list and vars
    bindingEquations := getBindingEquation(currentSystem, mapIncRowEqn);
    bindingEquations := List.flatten(List.map1r(bindingEquations, listGet, arrayList(mapEqnIncRow)));

    // Extract equations tagged as annotation(__OpenModelica_BoundaryCondition = true) and annotation(__OpenModelica_ApproximatedEquation = true)
    (approximatedEquations, boundaryConditionEquations) := getEquationsTaggedApproximatedOrBoundaryCondition(BackendEquation.equationList(currentSystem.orderedEqs), 1);

    if debug then
      BackendDump.dumpEquationList(List.map1r(approximatedEquations, BackendEquation.get, currentSystem.orderedEqs), "ApproximatedEquations");
      BackendDump.dumpEquationList(List.map1r(boundaryConditionEquations, BackendEquation.get, currentSystem.orderedEqs), "boundaryConditionEquations");
    end if;

    // get the Index mapping for approximated and constant equations
    approximatedEquations := List.flatten(List.map1r(approximatedEquations, listGet, arrayList(mapEqnIncRow)));
    boundaryConditionEquations := List.flatten(List.map1r(boundaryConditionEquations, listGet, arrayList(mapEqnIncRow)));

    // extract boundaryConditionTaggedEquations Variables
    boundaryConditionTaggedEquationSolvedVars := getBoundaryConditionVariables(boundaryConditionEquations, solvedEqsAndVarsInfo);

    if debug then
      print("\nApproximated and BoundaryCondition Equation Indexes :\n===========================================");
      print("\nApproximatedEquationIndexes      :" + dumplistInteger(approximatedEquations));
      print("\nBoundayConditionEquationIndexes  :" + dumplistInteger(boundaryConditionEquations));
      print("\n");
    end if;


    // extract knowns, BoundaryConditions and exactEquationVars
    (knowns, boundaryConditionVars, exactEquationVars, unMeasuredVariablesOfInterest) := getVariablesBlockCategories(currentSystem.orderedVars, allVarsList);
    // update the boundaryCondtions vars
    boundaryConditionVars := listAppend(boundaryConditionVars, boundaryConditionTaggedEquationSolvedVars) annotation(__OpenModelica_DisableListAppendWarning=true);

    if debug then
      print("\nVariablesCategories\n=============================");
      print("\nknownVars                    :" + dumplistInteger(knowns));
      print("\nboundaryConditionVars        :" + dumplistInteger(boundaryConditionVars));
      print("\nexactEquationVars            :" + dumplistInteger(exactEquationVars));
      print("\nadjacencyMatrix              :" + anyString(adjacencyMatrix) + "\n");
    end if;

    // dump the information
    dumpSetSVarsSolvedInfo(matchedEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Standard BLT of the original model");
    BackendDump.dumpVarList(List.map1r(listReverse(knowns), BackendVariable.getVarAt, currentSystem.orderedVars),"Variables of interest");
    BackendDump.dumpVarList(List.map1r(listReverse(boundaryConditionVars), BackendVariable.getVarAt, currentSystem.orderedVars),"Boundary conditions");
    dumpSetSVarsSolvedInfo(bindingEquations, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Binding equations");
    BackendDump.dumpEquationList(List.map1r(approximatedEquations, BackendEquation.get, currentSystem.orderedEqs), "Approximated equations");
    BackendDump.dumpEquationList(List.map1r(boundaryConditionEquations, BackendEquation.get, currentSystem.orderedEqs), "boundary condition equations");

    // get E-BLT Blocks
    ebltEqsLst := getEBLTEquations(knowns, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem);
    // remove binding equations from E-BLT
    ebltEqsLst := List.setDifferenceOnTrue(ebltEqsLst, bindingEquations, intEq);

    // dump EBLT Equations which computes variables of interest
    dumpSetSVarsSolvedInfo(ebltEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "E-BLT: equations that compute the variables of interest");

    (currentSystem, tempSetS, mappedEbltSetS, status, setBFailedBoundaryConditionEquations) := traverseEBLTAndExtractSetCAndSetS(currentSystem, ebltEqsLst, sBltAdjacencyMatrix, knowns, boundaryConditionVars, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, solvedEqsAndVarsInfo, debug, setBFailedBoundaryConditionEquations, bindingEquations);

    if not status then
      print("\nExtraction procedure failed for iteration count: " + intString(procedureCount) + ", re-running with modified model\n" + UNDERLINE + "\n");
    end if;

    procedureCount := procedureCount + 1;

  end while;

  print("\nExtraction procedure is successfully completed in iteration count: " + intString(procedureCount-1) + "\n" + UNDERLINE + "\n");

  // remove approximated equations from Set-C and Set-S
  ebltEqsLst := List.setDifferenceOnTrue(ebltEqsLst, approximatedEquations, intEq);
  tempSetS := List.setDifferenceOnTrue(tempSetS, approximatedEquations, intEq);

  // temporary work around for condition-1 failing, basically complex equations or array equations should not be present in Set-C and should be swaped another equation Set-S
  (ebltEqsLst, tempSetS, complexEquationList, swappedEquationList) := swapComplexEquationsInSetC(ebltEqsLst, tempSetS, mappedEbltSetS, currentSystem, mapIncRowEqn);

  if debug then
    dumpSetSVarsSolvedInfo(tempSetS, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Set-S Solved-Variables Information");
  end if;

  //print("\nUnmapped set of equations after extraction algorithm\n" + UNDERLINE + "\n" +"SET_C: "+dumplistInteger(ebltEqsLst)+"\n" +"SET_S: "+ dumplistInteger(tempSetS)+ "\n\n" );
  extractedVarsfromSetS := getVariablesAfterExtraction({}, tempSetS, sBltAdjacencyMatrix);
  extractedVarsfromSetS := List.setDifferenceOnTrue(extractedVarsfromSetS, knowns, intEq);

  setC := List.unique(getAbsoluteIndexHelper(ebltEqsLst, mapIncRowEqn));
  setS := List.unique(getAbsoluteIndexHelper(tempSetS, mapIncRowEqn));
  //setC := List.setDifferenceOnTrue(setC, setS, intEq);

  setC_Eq := getEquationsFromSBLTAndEBLT(setC, currentSystem.orderedEqs, {});
  setS_Eq := getEquationsFromSBLTAndEBLT(setS, currentSystem.orderedEqs, {});

  print("\nFinal set of equations after extraction algorithm\n" + UNDERLINE + "\n" +"SET_C: "+dumplistInteger(setC)+"\n" +"SET_S: "+ dumplistInteger(setS)+ "\n\n" );

  BackendDump.dumpEquationArray(BackendEquation.listEquation(setC_Eq), "SET_C");
  BackendDump.dumpEquationArray(BackendEquation.listEquation(setS_Eq), "SET_S");

  // get unmeasured variables
  unMeasuredVariables := List.map1r(listReverse(unMeasuredVariablesOfInterest), BackendVariable.getVarAt, currentSystem.orderedVars);

  // prepare outdiff vars (i.e) variables of interest
  outDiffVars := BackendVariable.listVar(List.map1r(knowns, BackendVariable.getVarAt, currentSystem.orderedVars));
  // set uncertain variables unreplaceable attributes to be true
  outDiffVars := BackendVariable.listVar(List.map1(BackendVariable.varList(outDiffVars), BackendVariable.setVarUnreplaceable, true));

  // read the measurements from csv file and set the start values of the variables of interest to be the measurements to help initialization
  (csvfileName, measurementcsvData) := readMeasurementsFromCSV(shared);

  // set the start values of the variables of interest to be the measurements for better convergence of the data reconciliation problem
  outDiffVars :=setStartValuesToMeasurements(outDiffVars, measurementcsvData, csvfileName);

  // prepare set-c residual equations and residual vars
  (_, residualEquations) := BackendEquation.traverseEquationArray(BackendEquation.listEquation(setC_Eq), BackendEquation.traverseEquationToScalarResidualForm, (shared.functionTree, {}));
  (residualEquations, residualVars) := BackendEquation.convertResidualsIntoSolvedEquations(listReverse(residualEquations), "$res_F_", 1);
  outResidualVars := BackendVariable.listVar(listReverse(residualVars));
  outResidualEqns := BackendEquation.listEquation(residualEquations);

  // prepare set-s other equations
  outOtherEqns := BackendEquation.listEquation(setS_Eq);
  // extract parameters from set-s and set-c equations
  paramVars := BackendEquation.equationsVars(BackendEquation.merge(outOtherEqns, outResidualEqns), shared.globalKnownVars);
  //setSVars  := BackendEquation.equationsVars(outOtherEqns, currentSystem.orderedVars);

  // prepare variables stucture from list of extracted equations
  outOtherVars := BackendVariable.listVar(List.map1r(extractedVarsfromSetS, BackendVariable.getVarAt, currentSystem.orderedVars));

  dumpSetSVars(outOtherVars, "Unknown variables in SET_S");
  //BackendDump.dumpVariables(BackendVariable.listVar(setSVars),"Unknown variables in SET_S_checks ");
  BackendDump.dumpVariables(BackendVariable.listVar(paramVars),"Parameters in SET_S");

  // write set-C equation to HTML file
  auxillaryConditionsFilename := shared.info.fileNamePrefix + "_AuxiliaryConditions.html";
  auxillaryEquations := dumpExtractedEquationsToHTML(BackendEquation.listEquation(setC_Eq), "Auxiliary conditions" + " (" + intString(BackendEquation.getNumberOfEquations(BackendEquation.listEquation(setC_Eq))) + ", " + intString(BackendEquation.equationArraySize(BackendEquation.listEquation(setC_Eq))) + ")");
  System.writeFile(auxillaryConditionsFilename, auxillaryEquations);

  // write set-S equation to HTML file
  intermediateEquationsFilename := shared.info.fileNamePrefix + "_IntermediateEquations.html";

  intermediateEquations := dumpExtractedEquationsToHTML(BackendEquation.listEquation(setS_Eq), "Intermediate equations for measured variables" + " (" + intString(BackendEquation.getNumberOfEquations(BackendEquation.listEquation(setS_Eq))) + ", " + intString(BackendEquation.equationArraySize(BackendEquation.listEquation(setS_Eq))) + ")");
  System.writeFile(intermediateEquationsFilename, intermediateEquations);

  // write relatedBoundaryConditions equations to a file
  dumpRelatedBoundaryConditionsEquations(setBFailedBoundaryConditionEquations, shared.info.fileNamePrefix);

  VerifyDataReconciliation(ebltEqsLst, tempSetS, knowns, boundaryConditionVars, sBltAdjacencyMatrix, solvedEqsAndVarsInfo, exactEquationVars, approximatedEquations, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, outOtherVars, setS_Eq, shared, setC, setS, listLength(unMeasuredVariablesOfInterest));

  if debug then
    BackendDump.dumpVariables(outDiffVars, "Jacobian_knownVariables");
    BackendDump.dumpVariables(outResidualVars, "Jacobian_outResidualVars");
    BackendDump.dumpVariables(outOtherVars, "Jacobian_outOtherVars");
    BackendDump.dumpEquationArray(outResidualEqns, "Jacobian_ResidualEquation");
    BackendDump.dumpEquationArray(outOtherEqns, "Jacobian_other_Equation");
  end if;

  // generate symbolicJacobian matrix F
  (simCodeJacobian, shared) := SymbolicJacobian.getSymbolicJacobian(outDiffVars, outResidualEqns, outResidualVars, outOtherEqns, outOtherVars, shared, outOtherVars, "F", false);

  // put the jacobian also into shared object
  shared.dataReconciliationData := SOME(BackendDAE.DATA_RECON(symbolicJacobian=simCodeJacobian, setcVars=outResidualVars, datareconinputs=outDiffVars, setBVars=SOME(BackendVariable.listVar(unMeasuredVariables)), symbolicJacobianH=NONE(), relatedBoundaryConditions = listLength(setBFailedBoundaryConditionEquations)));

  // Prepare the final DAE System with Set-C equations as residual equations
  currentSystem := BackendDAEUtil.setEqSystVars(currentSystem, BackendVariable.mergeVariables(outResidualVars, outOtherVars));
  currentSystem := BackendDAEUtil.setEqSystEqs(currentSystem, BackendEquation.merge(outResidualEqns, outOtherEqns));
  /* fix issue https://github.com/OpenModelica/OpenModelica/issues/12277
   * the removed equations should be set to empty, otherwise the removed equations
   * will be added to the final DAE system and cause the assertion failure in the data reconciliation problem which should not be the case
  */
  currentSystem.removedEqs :=  BackendEquation.emptyEqns();

  inputVars := BackendVariable.listVar(List.map1(BackendVariable.varList(outDiffVars), BackendVariable.setVarDirection, DAE.INPUT()));
  /* fix issue https://github.com/OpenModelica/OpenModelica/issues/13710
   * the shared.globalKnownVars should be updated with the  only input and parameter variables that are part of the
   * extraction algorithm, to avoid binding equations from the original model to avoid problems in code generation of removed vars and equations
  */
  shared := BackendDAEUtil.setSharedGlobalKnownVars(shared, BackendVariable.mergeVariables(BackendVariable.listVar(paramVars), inputVars));

  // write the list of known variables to the csv file with the headers
  if not System.regularFileExists(inDAE.shared.info.fileNamePrefix + "_Inputs.csv") then
    str := "Variable Names,Measured Value-x,HalfWidthConfidenceInterval\n";
    str := dumpToCsv(str, BackendVariable.varList(outDiffVars));
    System.writeFile(shared.info.fileNamePrefix + "_Inputs.csv", str);
  end if;

  // write the list of known variables to the correlation matrix csv file with the headers
  if not System.regularFileExists(inDAE.shared.info.fileNamePrefix + "_Correlation_Inputs.csv") then
    //str := "Variable Names,Measured Value-x,HalfWidthConfidenceInterval\n";
    str := dumpCorrelationVarsToCsv(BackendVariable.varList(outDiffVars));
    str := dumpToCsv(str + "\n", BackendVariable.varList(outDiffVars));
    System.writeFile(shared.info.fileNamePrefix + "_Correlation_Inputs.csv", str);
  end if;

  // write the new Reconciled vars and equations to .mo File
  modelicaFileName := shared.info.fileNamePrefix + "_Reconciled_tmp";
  modelName := "Reconciled_"+ System.stringReplace(shared.info.fileNamePrefix, ".","_");
  modelicaOutput := "/* This is a Reconciled Model which is generated by the Data Reconciliation extraction algorithm */\n";
  modelicaOutput := modelicaOutput + "model " + modelName ;
  // Variables Declaration section
  modelicaOutput := dumpExtractedVars(modelicaOutput, BackendVariable.varList(outDiffVars), "Variables of Interest");
  modelicaOutput := dumpExtractedVars(modelicaOutput, paramVars, "parameters in SET-S");
  modelicaOutput := dumpResidualVars(modelicaOutput, BackendVariable.varList(outResidualVars), "residualVars");
  modelicaOutput := dumpExtractedVars(modelicaOutput, BackendVariable.varList(outOtherVars), "remaining variables in setS");
  // Equation Declaration section
  modelicaOutput := modelicaOutput + "\nequation";
  modelicaOutput := dumpExtractedEquations(modelicaOutput, outResidualEqns, "set-C Canonical form");
  modelicaOutput := dumpExtractedEquations(modelicaOutput, outOtherEqns, "remaining equations in Set-S");
  modelicaOutput := modelicaOutput + "\nend " + modelName + ";";
  System.writeFile(modelicaFileName + ".mo", modelicaOutput);

  outDAE := BackendDAE.DAE({currentSystem}, shared);
end newExtractionAlgorithm;

// extract the "-sx =.csv" file path from simflags
function extractSxPath
  input String simflags;
  output String csvFilePath;
protected
  Integer nummatches;
  String filePath = "";
algorithm
  // if there is no -sx in the simflags, return
  if  System.stringFind(simflags, "-sx") < 0 then
    Error.addMessage(Error.INTERNAL_ERROR, {": No -sx flag found in simflags, hence no csv file will be read for setting start values of the variables of interest for data reconciliation initialization."});
    fail();
  end if;

  // should never fail!
  try
    (nummatches, {_, filePath}) := System.regex(simflags, "-sx[ \t]*=[ \t]*(\"[^\"]*\"|[^, \t]+)", 2, true);
    if nummatches == 2 then
      csvFilePath := System.stringReplace(filePath, " ", ""); // remove the double quotes if present in the file path
      csvFilePath := System.stringReplace(csvFilePath, "\"", ""); // remove the double quotes if present in the file path
      return;
    end if;
  else
    return "";
  end try;
end extractSxPath;

// read the csv file and extract the measurement data for setting start values for data reconciliation initialization.
protected function readMeasurementsFromCSV
  input BackendDAE.Shared shared;
  output String csvFileName;
  output list<tuple<String, String>> measurementData = {};
protected
  String content;
  list<String> tokens, lines;
  Absyn.Program p;
algorithm
  if isNone(shared.info.simflags) then
    Error.addMessage(Error.INTERNAL_ERROR, {": simflags is NONE, expected the simulation flags to be present in shared.info.simflags for reading measurements from csv file for data reconciliation initialization."});
    fail();
  end if;

  // extract the csv file path from simflags
  csvFileName := extractSxPath(Util.getOption(shared.info.simflags));

  if stringEmpty(csvFileName) then
    Error.addMessage(Error.INTERNAL_ERROR, {": No csv file provided or failed to read file with -sx flag in simflags."});
    fail();
  end if;

  // resolve uri if the csv file path is provided as a uri (e.g) modelica:/ or file:/, otherwise get the absolute path for the csv file
  if StringUtil.startsWith(System.tolower(csvFileName), "modelica:") or StringUtil.startsWith(System.tolower(csvFileName), "file:") then
    p := SymbolTable.getAbsyn();
    csvFileName := ProgramUtil.getFullPathFromUri(p, csvFileName, true);
  end if;

  content := System.readFile(csvFileName);

  if stringEmpty(content) then
    Error.addMessage(Error.INTERNAL_ERROR, {": Failed to read csv file content from " + csvFileName + " and hence start values can not be set."});
    fail();
  end if;

  lines := System.strtok(content, "\n");
  for line in lines loop
    line := System.stringReplace(line, ";", ",");
    line := System.trim(line);
    tokens := Util.stringSplitAtChar(line, ",");
    if not listEmpty(tokens) and listLength(tokens) >= 2 then
      measurementData := (listGet(tokens, 1), listGet(tokens, 2)) :: measurementData;
    end if;
  end for;
  //print("Extracted measurement data from csv file:\n" + anyString(listReverse(measurementData)) + "=>" + anyString(listLength(measurementData)) + "\n");
end readMeasurementsFromCSV;

protected function setStartValuesToMeasurements
  input BackendDAE.Variables inVariables;
  input list<tuple<String, String>> measurementData;
  input String csvFileName;
  output BackendDAE.Variables outVariables;
protected
  list<BackendDAE.Var> varList;
  String varName, valueStr;
  Real value;
  Boolean foundMeasurement;
algorithm
  varList := {};
  for var in BackendVariable.varList(inVariables) loop
    (valueStr, foundMeasurement) := checkVarExistenceInMeasurementData(var, measurementData);
    if not foundMeasurement then
      Error.addMessage(Error.INTERNAL_ERROR, {": Entry for variable of interest " + ComponentReferenceBasics.printComponentRefStr(var.varName) + " not found in the measurement csv file " + csvFileName});
      fail();
    end if;
    try
      value := stringReal(valueStr);
    else
      Error.addMessage(Error.INTERNAL_ERROR, {": Failed to convert the measurement value \"" + valueStr + "\" for variable of interest " + ComponentReferenceBasics.printComponentRefStr(var.varName) + " from csv file " + csvFileName + " to a valid Real number for setting start value for data reconciliation initialization."});
      fail();
    end try;
    var := BackendVariable.setVarStartValue(var, DAE.RCONST(value));
    varList := var :: varList;
  end for;
  outVariables := BackendVariable.listVar(listReverse(varList));
end setStartValuesToMeasurements;

protected function checkVarExistenceInMeasurementData
  input BackendDAE.Var var;
  input list<tuple<String, String>> measurementData;
  output String valueStr = "";
  output Boolean exists = false;
protected
  String varName;
algorithm
  for measurement in measurementData loop
    (varName, valueStr) := measurement;
    if varName == ComponentReference.crefStr(var.varName) then
      exists := true;
      break;
    end if;
  end for;
end checkVarExistenceInMeasurementData;

protected function dumpRelatedBoundaryConditionsEquations
  input list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations;
  input String fileNamePrefix;
protected
  BackendDAE.Equation eq;
  String str;
  Integer count;
algorithm
  count := 1;
  str :="";
  str := "<html>\n<body>\n<h2> Related boundary conditions" + " (" + intString(listLength(setBFailedBoundaryConditionEquations)) + ") " +"</h2>\n<ol>";
  if listEmpty(setBFailedBoundaryConditionEquations) then
    str := "The set of Related boundary conditions are empty.";
  else
    for i in setBFailedBoundaryConditionEquations loop
      (_, eq, _) := i;
      //str := str + intString(count) + ": "  + BackendDump.equationString(eq) + "\n";
      str := str + "\n" + "  <li>" + "(" +  intString(BackendEquation.equationSize(eq)) + "): " + BackendDump.equationString(eq) + " </li>";
      //count := count + 1;
    end for;
    str := str + "\n</ol>\n</body>\n</html>";
  end if;
  System.writeFile(fileNamePrefix + "_relatedBoundaryConditionsEquations.html", str);
end dumpRelatedBoundaryConditionsEquations;

public function extractBoundaryCondition
  "runs the new simplified version of the extraction algorithm for D.2
  which returns SET-B and SET-S'"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.EqSystem currentSystem;
  BackendDAE.EquationArray outOtherEqns, outBoundaryConditionEquations;
  list<BackendDAE.Equation> setS_Eq, failedboundaryConditionEquations;
  BackendDAE.AdjacencyMatrix adjacencyMatrix;
  array<list<Integer>> mapEqnIncRow;
  array<Integer> mapIncRowEqn = listArray({}), match1, match2;
  list<tuple<Integer,Integer>> solvedEqsAndVarsInfo = {};
  Integer varCount, eqCount;
  list<Integer> ebltEqsLst = {}, matchedEqsLst, approximatedEquations = {}, tempSetS, setS, boundaryConditionEquations, bindingEquations = {}, setSPrime;
  ExtAdjacencyMatrix sBltAdjacencyMatrix = {};
  list<BackendDAE.Var> paramVars, setSVars, knownVars, failedboundaryConditionVars, extraVarsinSetSPrime, unMeasuredVariables;
  BackendDAE.Jacobian simCodeJacobian;
  BackendDAE.Shared shared;
  String str, modelicaOutput, modelicaFileName, modelName, auxillaryConditionsFilename, auxillaryEquations, intermediateEquationsFilename, intermediateEquations, csvfileName;
  list<tuple<Integer, list<Integer>>> mappedEbltSetS;
  list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations;

  list<Integer> allVarsList, knowns = {}, boundaryConditionVars = {}, exactEquationVars, boundaryConditionTaggedEquationSolvedVars, unMeasuredVariablesOfInterest = {};
  BackendDAE.Variables inputVars, outDiffVars, outOtherVars, outBoundaryConditionVars;
  Integer procedureCount;
  list<tuple<String, String>> measurementcsvData;
  Boolean debug = false, status = false;

algorithm

  if Flags.isSet(Flags.DUMP_DATARECONCILIATION) then
    debug := true;
  end if ;

  {currentSystem} := inDAE.eqs;
  shared := inDAE.shared;

  print("\nModelInfo: " + shared.info.fileNamePrefix + "\n" + UNDERLINE + "\n\n");

  (currentSystem, shared) := setBoundaryConditionEquationsAndVars(currentSystem, inDAE.shared, debug);

  // run the recursive procedure until status = true
  procedureCount := 1;
  setBFailedBoundaryConditionEquations := {};
  while (not status) loop
    BackendDump.dumpVariables(currentSystem.orderedVars, "OrderedVariables");
    BackendDump.dumpEquationArray(currentSystem.orderedEqs, "OrderedEquation");
    //BackendDump.dumpVariables(shared.globalKnownVars, "GlobalKnownVars");

    allVarsList := List.intRange(BackendVariable.varsSize(currentSystem.orderedVars));
    varCount := currentSystem.orderedVars.numberOfVars;
    eqCount := BackendEquation.equationArraySize(currentSystem.orderedEqs);

    // get the adjacency matrix with the current square system
    (adjacencyMatrix, _, mapEqnIncRow, mapIncRowEqn) := BackendDAEUtil.adjacencyMatrixScalar(currentSystem, BackendDAE.NORMAL(), NONE(), BackendDAEUtil.isInitializationDAE(shared));

    // get adjacency matrix with equations and list of variables present (e.g) {(1,{2,3,4}),(2,{4,5,6})}
    sBltAdjacencyMatrix := getSBLTAdjacencyMatrix(adjacencyMatrix);

    // Perform standard matching on the square system
    (match1, match2, _, _, _) := Matching.RegularMatching(adjacencyMatrix, varCount, eqCount);

    BackendDump.dumpMatching(match1);

    // get list of solved Vars and equations
    (solvedEqsAndVarsInfo, matchedEqsLst) := getSolvedEquationAndVarsInfo(match1);

    // get the binding equation list and vars
    bindingEquations := getBindingEquation(currentSystem, mapIncRowEqn);
    bindingEquations := List.flatten(List.map1r(bindingEquations, listGet, arrayList(mapEqnIncRow)));

    // Extract equations tagged as annotation(__OpenModelica_BoundaryCondition = true) and annotation(__OpenModelica_ApproximatedEquation = true)
    (approximatedEquations, boundaryConditionEquations) := getEquationsTaggedApproximatedOrBoundaryCondition(BackendEquation.equationList(currentSystem.orderedEqs), 1);

    if debug then
      BackendDump.dumpEquationList(List.map1r(approximatedEquations, BackendEquation.get, currentSystem.orderedEqs), "ApproximatedEquations");
      BackendDump.dumpEquationList(List.map1r(boundaryConditionEquations, BackendEquation.get, currentSystem.orderedEqs), "boundaryConditionEquations");
    end if;

    // get the Index mapping for approximated and constant equations
    approximatedEquations := List.flatten(List.map1r(approximatedEquations, listGet, arrayList(mapEqnIncRow)));
    boundaryConditionEquations := List.flatten(List.map1r(boundaryConditionEquations, listGet, arrayList(mapEqnIncRow)));

    // extract boundaryConditionTaggedEquations Variables
    boundaryConditionTaggedEquationSolvedVars := getBoundaryConditionVariables(boundaryConditionEquations, solvedEqsAndVarsInfo);

    if debug then
      print("\nApproximated and BoundaryCondition Equation Indexes :\n===========================================");
      print("\nApproximatedEquationIndexes      :" + dumplistInteger(approximatedEquations));
      print("\nBoundayConditionEquationIndexes  :" + dumplistInteger(boundaryConditionEquations));
      print("\n");
    end if;


    // extract knowns, BoundaryConditions and exactEquationVars
    (knowns, boundaryConditionVars, exactEquationVars, unMeasuredVariablesOfInterest) := getVariablesBlockCategories(currentSystem.orderedVars, allVarsList);
    // update the boundaryCondtions vars
    boundaryConditionVars := listAppend(boundaryConditionVars, boundaryConditionTaggedEquationSolvedVars) annotation(__OpenModelica_DisableListAppendWarning=true);

    if debug then
      print("\nVariablesCategories\n=============================");
      print("\nknownVars                    :" + dumplistInteger(knowns));
      print("\nboundaryConditionVars        :" + dumplistInteger(boundaryConditionVars));
      print("\nexactEquationVars            :" + dumplistInteger(exactEquationVars));
      print("\nadjacencyMatrix              :" + anyString(adjacencyMatrix) + "\n");
    end if;

    // dump the information
    dumpSetSVarsSolvedInfo(matchedEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Standard BLT of the original model");
    BackendDump.dumpVarList(List.map1r(listReverse(knowns), BackendVariable.getVarAt, currentSystem.orderedVars),"Variables of interest");
    BackendDump.dumpVarList(List.map1r(listReverse(boundaryConditionVars), BackendVariable.getVarAt, currentSystem.orderedVars),"Boundary conditions");
    dumpSetSVarsSolvedInfo(bindingEquations, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Binding equations");
    BackendDump.dumpEquationList(List.map1r(approximatedEquations, BackendEquation.get, currentSystem.orderedEqs), "Approximated equations");
    BackendDump.dumpEquationList(List.map1r(boundaryConditionEquations, BackendEquation.get, currentSystem.orderedEqs), "boundary condition equations");

    // get E-BLT Blocks
    ebltEqsLst := getEBLTEquations(knowns, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem);
    // remove binding equations from E-BLT
    ebltEqsLst := List.setDifferenceOnTrue(ebltEqsLst, bindingEquations, intEq);

    // dump EBLT Equations which computes variables of interest
    dumpSetSVarsSolvedInfo(ebltEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "E-BLT: equations that compute the variables of interest");

    (currentSystem, tempSetS, mappedEbltSetS, status, setBFailedBoundaryConditionEquations) := traverseEBLTAndExtractSetCAndSetS(currentSystem, ebltEqsLst, sBltAdjacencyMatrix, knowns, boundaryConditionVars, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, solvedEqsAndVarsInfo, debug, setBFailedBoundaryConditionEquations, bindingEquations);

    if not status then
      print("\nExtraction procedure failed for iteration count: " + intString(procedureCount) + ", re-running with modified model\n" + UNDERLINE + "\n");
    end if;

    procedureCount := procedureCount + 1;

  end while;

  print("\nExtraction procedure is successfully completed in iteration count: " + intString(procedureCount-1) + "\n" + UNDERLINE + "\n");

  dumpFailedBoundaryConditionEquationAndVars(setBFailedBoundaryConditionEquations, currentSystem.orderedVars);

  (_, setSPrime, failedboundaryConditionEquations, failedboundaryConditionVars, status) := ExtractSetSPrime(currentSystem, setBFailedBoundaryConditionEquations, sBltAdjacencyMatrix, knowns, boundaryConditionVars, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, solvedEqsAndVarsInfo, bindingEquations, debug);

  // remove approximated equations from Set-S_Prime
  setSPrime := List.setDifferenceOnTrue(setSPrime, approximatedEquations, intEq);

  if debug then
    dumpSetSVarsSolvedInfo(setSPrime, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Set-S Solved-Variables Information");
  end if;

  setS := List.unique(getAbsoluteIndexHelper(setSPrime, mapIncRowEqn));

  setS_Eq := getEquationsFromSBLTAndEBLT(setS, currentSystem.orderedEqs, {});
  //setS_Eq := listAppend(failedboundaryConditionEquations, setS_Eq);

  print("\nFinal set of equations after extraction algorithm\n" + UNDERLINE + "\n");
  BackendDump.dumpEquationArray(BackendEquation.listEquation(failedboundaryConditionEquations), "SET_B");
  BackendDump.dumpEquationArray(BackendEquation.listEquation(setS_Eq), "SET_S'");

  paramVars := BackendEquation.equationsVars(BackendEquation.listEquation(listAppend(failedboundaryConditionEquations, setS_Eq)), shared.globalKnownVars);
  setSVars  := BackendEquation.equationsVars(BackendEquation.listEquation(listAppend(failedboundaryConditionEquations, setS_Eq)), currentSystem.orderedVars);
  (knownVars, setSVars) := List.extractOnTrue(setSVars, BackendVariable.varHasUncertainValueRefine); // filter the variables of iterest and intermediate Vars

  (_, setSVars) := List.extract1OnTrue(setSVars, isBoundaryConditionVars, failedboundaryConditionVars); // filter the variables of iterest and intermediate Vars

  (extraVarsinSetSPrime, _) := List.extract1OnTrue(setSVars, isBoundaryConditionVars, List.map1r(listReverse(boundaryConditionVars), BackendVariable.getVarAt, currentSystem.orderedVars)); // filter the overdetermined variables in set-S'

  BackendDump.dumpVarList(failedboundaryConditionVars, "Boundary condition Vars'");
  BackendDump.dumpVarList(setSVars, "Intermediate vars in set-S'");
  BackendDump.dumpVarList(knownVars, "Known vars in set-S'");
  BackendDump.dumpVarList(paramVars, "Param vars in set-S'");
  //BackendDump.dumpVarList(extraVarsinSetSPrime, "extra vars in set-S'");

  // get unmeasured variables
  unMeasuredVariables := List.map1r(listReverse(unMeasuredVariablesOfInterest), BackendVariable.getVarAt, currentSystem.orderedVars);

  // prepare outdiff vars (i.e) variables of interest
  outDiffVars := BackendVariable.listVar(List.map1r(knowns, BackendVariable.getVarAt, currentSystem.orderedVars));

  // set uncertain variables unreplaceable attributes to be true
  outDiffVars := BackendVariable.listVar(List.map1(BackendVariable.varList(outDiffVars), BackendVariable.setVarUnreplaceable, true));

  // read the measurements from csv file and set the start values of the variables of interest to be the measurements to help initialization
  (csvfileName, measurementcsvData) := readMeasurementsFromCSV(shared);

  // set the start values of the variables of interest to be the measurements for better convergence of the data reconciliation problem
  outDiffVars :=setStartValuesToMeasurements(outDiffVars, measurementcsvData, csvfileName);

  // set boundaryConditionsVars unreplaceable attributes to be true
  outBoundaryConditionVars := BackendVariable.listVar(List.map1(listReverse(failedboundaryConditionVars), BackendVariable.setVarUnreplaceable, true));

  // boundary condition equations
  outBoundaryConditionEquations := BackendEquation.listEquation(failedboundaryConditionEquations);

  // prepare set-s other equations
  outOtherEqns := BackendEquation.listEquation(setS_Eq);

  // prepare variables stucture from list of extracted equations
  outOtherVars := BackendVariable.listVar(setSVars);

  //dumpSetSVars(outOtherVars, "Unknown variables in SET_S'");

  // write set-B equation to HTML file
  auxillaryConditionsFilename := shared.info.fileNamePrefix + "_BoundaryConditionsEquations.html";
  auxillaryEquations := dumpExtractedEquationsToHTML(outBoundaryConditionEquations, "Boundary conditions" + " (" + intString(BackendEquation.getNumberOfEquations(outBoundaryConditionEquations)) + ", " + intString(BackendEquation.equationArraySize(outBoundaryConditionEquations)) + ")");
  System.writeFile(auxillaryConditionsFilename, auxillaryEquations);

  // write set-S' equation to HTML file
  intermediateEquationsFilename := shared.info.fileNamePrefix + "_BoundaryConditionIntermediateEquations.html";
  intermediateEquations := dumpExtractedEquationsToHTML(outOtherEqns, "Intermediate equations" + " (" + intString(BackendEquation.getNumberOfEquations(outOtherEqns)) + ", " + intString(BackendEquation.equationArraySize(outOtherEqns)) + ")");
  System.writeFile(intermediateEquationsFilename, intermediateEquations);

  VerifySetSPrime(outBoundaryConditionVars, outOtherVars, outDiffVars, extraVarsinSetSPrime, outBoundaryConditionEquations, outOtherEqns, shared, listLength(ebltEqsLst), listLength(setBFailedBoundaryConditionEquations), false);

  if debug then
    BackendDump.dumpVariables(outDiffVars, "Jacobian_knownVariables");
    BackendDump.dumpEquationArray(outBoundaryConditionEquations, "Jacobian_ResidualEquation");
    BackendDump.dumpVariables(outBoundaryConditionVars, "Jacobian_outResidualVars");
    BackendDump.dumpEquationArray(outOtherEqns, "Jacobian_outOtherEquations");
    BackendDump.dumpVariables(outOtherVars, "Jacobian_outOtherVars");
  end if;

  // generate symbolicJacobian matrix F
  (simCodeJacobian, shared) := SymbolicJacobian.getSymbolicJacobian(outDiffVars, outBoundaryConditionEquations, outBoundaryConditionVars, outOtherEqns, outOtherVars, shared, outOtherVars, "F", false);

  // put the jacobian also into shared object
  shared.dataReconciliationData := SOME(BackendDAE.DATA_RECON(symbolicJacobian=simCodeJacobian, setcVars=outBoundaryConditionVars, datareconinputs=outDiffVars, setBVars=SOME(BackendVariable.listVar(unMeasuredVariables)), symbolicJacobianH=NONE(), relatedBoundaryConditions = listLength(setBFailedBoundaryConditionEquations)));

  // Prepare the final DAE System with Set-B and Set-S' equations
  currentSystem := BackendDAEUtil.setEqSystEqs(currentSystem, BackendEquation.merge(outBoundaryConditionEquations, outOtherEqns));
  currentSystem := BackendDAEUtil.setEqSystVars(currentSystem, BackendVariable.mergeVariables(outBoundaryConditionVars, outOtherVars));
  /* fix issue https://github.com/OpenModelica/OpenModelica/issues/12277
   * the removed equations should be set to empty, otherwise the removed equations
   * will be added to the final DAE system and cause the assertion failure in the data reconciliation problem which should not be the case
  */
  currentSystem.removedEqs :=  BackendEquation.emptyEqns();

  inputVars := BackendVariable.listVar(List.map1(BackendVariable.varList(outDiffVars), BackendVariable.setVarDirection, DAE.INPUT()));
  shared := BackendDAEUtil.setSharedGlobalKnownVars(shared, BackendVariable.mergeVariables(BackendVariable.listVar(paramVars), inputVars));

  // BackendDump.dumpVariables(currentSystem.orderedVars, "FinalOrderedVariables");
  // BackendDump.dumpEquationArray(currentSystem.orderedEqs, "FinalOrderedEquation");
  // BackendDump.dumpVariables(shared.globalKnownVars, "FinalGlobalKnownVars");

  // write the list of boundary condition variables to txt file "XXX_BoundaryConditionVars.txt"
  str := dumpToCsv("", BackendVariable.varList(outBoundaryConditionVars));
  System.writeFile(shared.info.fileNamePrefix + "_BoundaryConditionVars.txt", str);


  // write the new Reconciled vars and equations to .mo File
  modelicaFileName := shared.info.fileNamePrefix + "_Reconciled_tmp";
  modelName := "Reconciled_"+ System.stringReplace(shared.info.fileNamePrefix, ".","_");
  modelicaOutput := "/* This is a Reconciled Model which is generated by the Boundary condition extraction algorithm */\n";
  modelicaOutput := modelicaOutput + "model " + modelName;
  // Variables Declaration section
  modelicaOutput := dumpExtractedVars(modelicaOutput, BackendVariable.varList(outDiffVars), "Variables of Interest");
  modelicaOutput := dumpExtractedVars(modelicaOutput, paramVars, "parameters in SET-S");
  modelicaOutput := dumpExtractedVars(modelicaOutput, failedboundaryConditionVars, "boundary condition Vars");
  //modelicaOutput := dumpResidualVars(modelicaOutput, BackendVariable.varList(outResidualVars), "residualVars");
  modelicaOutput := dumpExtractedVars(modelicaOutput, BackendVariable.varList(outOtherVars), "remaining variables in setS");
  // Equation Declaration section
  modelicaOutput := modelicaOutput + "\nequation";
  modelicaOutput := dumpExtractedEquations(modelicaOutput, BackendEquation.listEquation(failedboundaryConditionEquations), "boundary condition equations");
  modelicaOutput := dumpExtractedEquations(modelicaOutput, outOtherEqns, "remaining equations in Set-S'");
  modelicaOutput := modelicaOutput + "\nend " + modelName + ";";
  System.writeFile(modelicaFileName + ".mo", modelicaOutput);

  // update the DAE with new system of equations and vars computed by the dataReconciliation extraction algorithm
  outDAE := BackendDAE.DAE({currentSystem}, shared);
end extractBoundaryCondition;


public function stateEstimation
  "runs the stateEstimation extraction algorithm
  which returns SET-C, SET-S and SET-S'"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.EqSystem currentSystem;
  BackendDAE.EquationArray outOtherEqns, outOtherEqnsSetSPrime, outResidualEqns, outBoundaryConditionEquations;
  list<BackendDAE.Equation> setC_Eq, setS_Eq, setSPrime_Eq, residualEquations, failedboundaryConditionEquations, allDaeEqs;
  BackendDAE.AdjacencyMatrix adjacencyMatrix;
  array<list<Integer>> mapEqnIncRow;
  array<Integer> mapIncRowEqn = listArray({}), match1, match2;
  list<tuple<Integer,Integer>> solvedEqsAndVarsInfo = {};
  Integer varCount, eqCount;
  list<Integer> ebltEqsLst = {}, matchedEqsLst, approximatedEquations = {}, setC, tempSetS = {}, setS, boundaryConditionEquations, bindingEquations = {}, setSPrime, unMeasuredEqsLst;
  ExtAdjacencyMatrix sBltAdjacencyMatrix = {};
  list<BackendDAE.Var> paramVars, setSVars, residualVars, knownVars, failedboundaryConditionVars, extraVarsinSetSPrime, unMeasuredVariables;
  BackendDAE.Jacobian simCodeJacobian, simCodeJacobianH;
  BackendDAE.Shared shared;
  String str, modelicaOutput, modelicaFileName, modelName, auxillaryConditionsFilename, auxillaryEquations, intermediateEquationsFilename, intermediateEquations, csvfileName;
  list<tuple<Integer, list<Integer>>> mappedEbltSetS;
  list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations;

  list<Integer> allVarsList, knowns = {}, unMeasuredVariablesOfInterest = {}, failedboundaryConditionEquationIndex, boundaryConditionVars = {}, exactEquationVars = {}, extractedVarsfromSetS, boundaryConditionTaggedEquationSolvedVars;
  BackendDAE.Variables inputVars, outDiffVars, outOtherVars, outResidualVars, outBoundaryConditionVars, outOtherVarsSetSPrime;
  Integer procedureCount, numRelatedBoundaryConditions;
  list<tuple<String, String>> measurementcsvData;
  Boolean debug = false, status = false;

algorithm

  if Flags.isSet(Flags.DUMP_DATARECONCILIATION) then
    debug := true;
  end if ;

  {currentSystem} := inDAE.eqs;
  shared := inDAE.shared;

  print("\nModelInfo: " + shared.info.fileNamePrefix + "\n" + UNDERLINE + "\n\n");

  (currentSystem, shared) := setBoundaryConditionEquationsAndVars(currentSystem, inDAE.shared, debug);

  // run the recursive procedure until status = true
  procedureCount := 1;
  setBFailedBoundaryConditionEquations := {};
  while (not status) loop
    BackendDump.dumpVariables(currentSystem.orderedVars, "OrderedVariables");
    BackendDump.dumpEquationArray(currentSystem.orderedEqs, "OrderedEquation");
    //BackendDump.dumpVariables(shared.globalKnownVars, "GlobalKnownVars");

    allVarsList := List.intRange(BackendVariable.varsSize(currentSystem.orderedVars));
    varCount := currentSystem.orderedVars.numberOfVars;
    eqCount := BackendEquation.equationArraySize(currentSystem.orderedEqs);

    // get the adjacency matrix with the current square system
    (adjacencyMatrix, _, mapEqnIncRow, mapIncRowEqn) := BackendDAEUtil.adjacencyMatrixScalar(currentSystem, BackendDAE.NORMAL(), NONE(), BackendDAEUtil.isInitializationDAE(shared));

    // get adjacency matrix with equations and list of variables present (e.g) {(1,{2,3,4}),(2,{4,5,6})}
    sBltAdjacencyMatrix := getSBLTAdjacencyMatrix(adjacencyMatrix);

    // Perform standard matching on the square system
    (match1, match2, _, _, _) := Matching.RegularMatching(adjacencyMatrix, varCount, eqCount);

    BackendDump.dumpMatching(match1);

    // get list of solved Vars and equations
    (solvedEqsAndVarsInfo, matchedEqsLst) := getSolvedEquationAndVarsInfo(match1);

    // get the binding equation list and vars
    bindingEquations := getBindingEquation(currentSystem, mapIncRowEqn);
    bindingEquations := List.flatten(List.map1r(bindingEquations, listGet, arrayList(mapEqnIncRow)));

    // Extract equations tagged as annotation(__OpenModelica_BoundaryCondition = true) and annotation(__OpenModelica_ApproximatedEquation = true)
    (approximatedEquations, boundaryConditionEquations) := getEquationsTaggedApproximatedOrBoundaryCondition(BackendEquation.equationList(currentSystem.orderedEqs), 1);

    if debug then
      BackendDump.dumpEquationList(List.map1r(approximatedEquations, BackendEquation.get, currentSystem.orderedEqs), "ApproximatedEquations");
      BackendDump.dumpEquationList(List.map1r(boundaryConditionEquations, BackendEquation.get, currentSystem.orderedEqs), "boundaryConditionEquations");
    end if;

    // get the Index mapping for approximated and constant equations
    approximatedEquations := List.flatten(List.map1r(approximatedEquations, listGet, arrayList(mapEqnIncRow)));
    boundaryConditionEquations := List.flatten(List.map1r(boundaryConditionEquations, listGet, arrayList(mapEqnIncRow)));

    // extract boundaryConditionTaggedEquations Variables
    boundaryConditionTaggedEquationSolvedVars := getBoundaryConditionVariables(boundaryConditionEquations, solvedEqsAndVarsInfo);

    if debug then
      print("\nApproximated and BoundaryCondition Equation Indexes :\n===========================================");
      print("\nApproximatedEquationIndexes      :" + dumplistInteger(approximatedEquations));
      print("\nBoundayConditionEquationIndexes  :" + dumplistInteger(boundaryConditionEquations));
      print("\n");
    end if;


    // extract knowns, BoundaryConditions and exactEquationVars
    (knowns, boundaryConditionVars, exactEquationVars, unMeasuredVariablesOfInterest) := getVariablesBlockCategories(currentSystem.orderedVars, allVarsList);
    // update the boundaryCondtions vars
    boundaryConditionVars := listAppend(boundaryConditionVars, boundaryConditionTaggedEquationSolvedVars) annotation(__OpenModelica_DisableListAppendWarning=true);

    if debug then
      print("\nVariablesCategories\n=============================");
      print("\nknownVars                    :" + dumplistInteger(knowns));
      print("\nunMeasuredVars               :" + dumplistInteger(unMeasuredVariablesOfInterest));
      print("\nboundaryConditionVars        :" + dumplistInteger(boundaryConditionVars));
      print("\nexactEquationVars            :" + dumplistInteger(exactEquationVars));
      print("\nadjacencyMatrix              :" + anyString(adjacencyMatrix) + "\n");
    end if;

    // dump the information
    dumpSetSVarsSolvedInfo(matchedEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Standard BLT of the original model");
    BackendDump.dumpVarList(List.map1r(listReverse(knowns), BackendVariable.getVarAt, currentSystem.orderedVars),"Variables of interest");
    BackendDump.dumpVarList(List.map1r(listReverse(unMeasuredVariablesOfInterest), BackendVariable.getVarAt, currentSystem.orderedVars),"unMeasured Variables of interest");
    BackendDump.dumpVarList(List.map1r(listReverse(boundaryConditionVars), BackendVariable.getVarAt, currentSystem.orderedVars),"Boundary conditions");
    dumpSetSVarsSolvedInfo(bindingEquations, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Binding equations");
    BackendDump.dumpEquationList(List.map1r(approximatedEquations, BackendEquation.get, currentSystem.orderedEqs), "Approximated equations");
    BackendDump.dumpEquationList(List.map1r(boundaryConditionEquations, BackendEquation.get, currentSystem.orderedEqs), "boundary condition equations");

    // get E-BLT Blocks
    ebltEqsLst := getEBLTEquations(knowns, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem);
    // remove binding equations from E-BLT
    ebltEqsLst := List.setDifferenceOnTrue(ebltEqsLst, bindingEquations, intEq);

    // dump EBLT Equations which computes variables of interest
    dumpSetSVarsSolvedInfo(ebltEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "E-BLT: equations that compute the variables of interest");

    (currentSystem, tempSetS, mappedEbltSetS, status, setBFailedBoundaryConditionEquations) := traverseEBLTAndExtractSetCAndSetS(currentSystem, ebltEqsLst, sBltAdjacencyMatrix, knowns, boundaryConditionVars, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, solvedEqsAndVarsInfo, debug, setBFailedBoundaryConditionEquations, bindingEquations);

    if not status then
      print("\nExtraction procedure failed for iteration count: " + intString(procedureCount) + ", re-running with modified model\n" + UNDERLINE + "\n");
    end if;

    procedureCount := procedureCount + 1;

  end while;

  print("\nExtraction procedure is successfully completed in iteration count: " + intString(procedureCount-1) + "\n" + UNDERLINE + "\n");

  // remove approximated equations from Set-C and Set-S
  ebltEqsLst := List.setDifferenceOnTrue(ebltEqsLst, approximatedEquations, intEq);
  tempSetS := List.setDifferenceOnTrue(tempSetS, approximatedEquations, intEq);

  extractedVarsfromSetS := getVariablesAfterExtraction({}, tempSetS, sBltAdjacencyMatrix);
  extractedVarsfromSetS := List.setDifferenceOnTrue(extractedVarsfromSetS, knowns, intEq);

  setC := List.unique(getAbsoluteIndexHelper(ebltEqsLst, mapIncRowEqn));
  setS := List.unique(getAbsoluteIndexHelper(tempSetS, mapIncRowEqn));
  //setC := List.setDifferenceOnTrue(setC, setS, intEq);

  setC_Eq := getEquationsFromSBLTAndEBLT(setC, currentSystem.orderedEqs, {});
  setS_Eq := getEquationsFromSBLTAndEBLT(setS, currentSystem.orderedEqs, {});

  print("\nFinal set of equations after extraction algorithm\n" + UNDERLINE + "\n" +"SET_C: "+dumplistInteger(setC)+"\n" +"SET_S: "+ dumplistInteger(setS)+ "\n\n" );

  BackendDump.dumpEquationArray(BackendEquation.listEquation(setC_Eq), "SET_C");
  BackendDump.dumpEquationArray(BackendEquation.listEquation(setS_Eq), "SET_S");

  // prepare outdiff vars (i.e) variables of interest
  outDiffVars := BackendVariable.listVar(List.map1r(knowns, BackendVariable.getVarAt, currentSystem.orderedVars));
  // set uncertain variables unreplaceable attributes to be true
  outDiffVars := BackendVariable.listVar(List.map1(BackendVariable.varList(outDiffVars), BackendVariable.setVarUnreplaceable, true));

  // read the measurements from csv file and set the start values of the variables of interest to be the measurements to help initialization
  (csvfileName, measurementcsvData) := readMeasurementsFromCSV(shared);

  // set the start values of the variables of interest to be the measurements for better convergence of the data reconciliation problem
  outDiffVars :=setStartValuesToMeasurements(outDiffVars, measurementcsvData, csvfileName);

  // prepare set-c residual equations and residual vars
  (_, residualEquations) := BackendEquation.traverseEquationArray(BackendEquation.listEquation(setC_Eq), BackendEquation.traverseEquationToScalarResidualForm, (shared.functionTree, {}));
  (residualEquations, residualVars) := BackendEquation.convertResidualsIntoSolvedEquations(listReverse(residualEquations), "$res_F_", 1);
  outResidualVars := BackendVariable.listVar(listReverse(residualVars));
  outResidualEqns := BackendEquation.listEquation(residualEquations);

  // prepare set-s other equations
  outOtherEqns := BackendEquation.listEquation(setS_Eq);
  // extract parameters from set-s equations
  paramVars := BackendEquation.equationsVars(BackendEquation.merge(outOtherEqns, outResidualEqns), shared.globalKnownVars);
  //setSVars  := BackendEquation.equationsVars(outOtherEqns, currentSystem.orderedVars);

  // prepare variables stucture from list of extracted equations
  outOtherVars := BackendVariable.listVar(List.map1r(extractedVarsfromSetS, BackendVariable.getVarAt, currentSystem.orderedVars));

  dumpSetSVars(outOtherVars, "Unknown variables in SET_S");
  //BackendDump.dumpVariables(BackendVariable.listVar(setSVars),"Unknown variables in SET_S_checks ");
  BackendDump.dumpVariables(BackendVariable.listVar(paramVars),"Parameters in SET_S");

  // write set-C equation to HTML file
  auxillaryConditionsFilename := shared.info.fileNamePrefix + "_AuxiliaryConditions.html";
  auxillaryEquations := dumpExtractedEquationsToHTML(BackendEquation.listEquation(setC_Eq), "Auxiliary conditions" + " (" + intString(BackendEquation.getNumberOfEquations(BackendEquation.listEquation(setC_Eq))) + ", " + intString(BackendEquation.equationArraySize(BackendEquation.listEquation(setC_Eq))) + ")");
  System.writeFile(auxillaryConditionsFilename, auxillaryEquations);

  // write set-S equation to HTML file
  intermediateEquationsFilename := shared.info.fileNamePrefix + "_IntermediateEquations.html";

  intermediateEquations := dumpExtractedEquationsToHTML(BackendEquation.listEquation(setS_Eq), "Intermediate equations for measured variables" + " (" + intString(BackendEquation.getNumberOfEquations(BackendEquation.listEquation(setS_Eq))) + ", " + intString(BackendEquation.equationArraySize(BackendEquation.listEquation(setS_Eq))) + ")");
  System.writeFile(intermediateEquationsFilename, intermediateEquations);

  // write relatedBoundaryConditions equations to a file
  dumpRelatedBoundaryConditionsEquations(setBFailedBoundaryConditionEquations, shared.info.fileNamePrefix);

  /* count the number of failed boundary conditions, as unmeasured variables of interest will be added to the list
   * when computing extraction algorithm for setSPrime
   */
  numRelatedBoundaryConditions := listLength(setBFailedBoundaryConditionEquations);

  VerifyDataReconciliation(ebltEqsLst, tempSetS, knowns, boundaryConditionVars, sBltAdjacencyMatrix, solvedEqsAndVarsInfo, exactEquationVars, approximatedEquations, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, outOtherVars, setS_Eq, shared, setC, setS, listLength(unMeasuredVariablesOfInterest));

  /*
   * Compute the boundary conditions algorithm for unmeasured variables of interest
  */

  // get equations that computes unmeasured variables Of interest
  unMeasuredEqsLst := getEBLTEquations(unMeasuredVariablesOfInterest, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem);
  // remove binding equations from E-BLT
  unMeasuredEqsLst := List.setDifferenceOnTrue(unMeasuredEqsLst, bindingEquations, intEq);

  unMeasuredVariables := List.map1r(listReverse(unMeasuredVariablesOfInterest), BackendVariable.getVarAt, currentSystem.orderedVars);

  dumpFailedBoundaryConditionEquationAndVars(setBFailedBoundaryConditionEquations, currentSystem.orderedVars, unMeasuredVariables, true);

  // prepare unmeasured equation list, along with boundary condition equations that failed the extraction of set-C and set-S
  (setBFailedBoundaryConditionEquations, failedboundaryConditionEquationIndex) := prepareUnmeasuredVariablesEquations(unMeasuredEqsLst, sBltAdjacencyMatrix, knowns, solvedEqsAndVarsInfo, currentSystem.orderedEqs, currentSystem.orderedVars, mapIncRowEqn, setBFailedBoundaryConditionEquations);

  dumpSetSVarsSolvedInfo(unMeasuredEqsLst, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "E-BLT: equations in the BLT that compute the unmeasured variables of interest");

  (_, setSPrime, failedboundaryConditionEquations, failedboundaryConditionVars, status) := ExtractSetSPrime(currentSystem, setBFailedBoundaryConditionEquations, sBltAdjacencyMatrix, knowns, boundaryConditionVars, currentSystem.orderedVars, currentSystem.orderedEqs, mapIncRowEqn, solvedEqsAndVarsInfo, bindingEquations, debug);

  setSPrime := List.unique(listAppend(failedboundaryConditionEquationIndex, setSPrime));
  // remove approximated equations from Set-S_Prime
  setSPrime := List.setDifferenceOnTrue(setSPrime, approximatedEquations, intEq);
  setSPrime := List.setDifferenceOnTrue(setSPrime, unMeasuredEqsLst, intEq);

  if debug then
    dumpSetSVarsSolvedInfo(setSPrime, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Set-SPrime Solved-Variables Information");
  end if;

  setSPrime := List.unique(getAbsoluteIndexHelper(setSPrime, mapIncRowEqn));

  setSPrime_Eq := getEquationsFromSBLTAndEBLT(setSPrime, currentSystem.orderedEqs, {});
  // combine set-S Prime with setB
  //setSPrime_Eq := List.unique(listAppend(setSPrime_Eq, failedboundaryConditionEquations));

  BackendDump.dumpEquationArray(BackendEquation.listEquation(failedboundaryConditionEquations), "SET_B");
  BackendDump.dumpEquationArray(BackendEquation.listEquation(setSPrime_Eq), "SET_SPrime");

  paramVars := BackendEquation.equationsVars(BackendEquation.listEquation(setSPrime_Eq), shared.globalKnownVars);
  setSVars  := BackendEquation.equationsVars(BackendEquation.listEquation(setSPrime_Eq), currentSystem.orderedVars);
  (knownVars, setSVars) := List.extractOnTrue(setSVars, BackendVariable.varHasUncertainValueRefine); // filter the variables of iterest and intermediate Vars

  (_, setSVars) := List.extract1OnTrue(setSVars, isBoundaryConditionVars, failedboundaryConditionVars); // filter the variables of iterest and intermediate Vars

  (extraVarsinSetSPrime, _) := List.extract1OnTrue(setSVars, isBoundaryConditionVars, List.map1r(listReverse(boundaryConditionVars), BackendVariable.getVarAt, currentSystem.orderedVars)); // filter the overdetermined variables in set-S'

  if debug then
    //failedboundaryConditionVars := listAppend(setSVars, failedboundaryConditionVars);
    BackendDump.dumpVarList(unMeasuredVariables, "unmeasured variables");
    BackendDump.dumpVarList(setSVars, "Intermediate vars in set-S'");
    BackendDump.dumpVarList(knownVars, "Known vars in set-S'");
    BackendDump.dumpVarList(paramVars, "Param vars in set-S'");
    BackendDump.dumpVarList(extraVarsinSetSPrime, "extra vars in set-S'");
  end if;

  // set unmeasured variables unreplaceable attributes to be true
  outBoundaryConditionVars := BackendVariable.listVar(List.map1(listReverse(unMeasuredVariables), BackendVariable.setVarUnreplaceable, true));

  // boundary condition equations
  outBoundaryConditionEquations := BackendEquation.listEquation(failedboundaryConditionEquations);

  // prepare variables stucture from list of extracted equations for boundary conditions
  outOtherEqnsSetSPrime := BackendEquation.listEquation(setSPrime_Eq);

  // prepare intermediate vars in SET-SPRime
  outOtherVarsSetSPrime := BackendVariable.listVar(setSVars);

  dumpSetSVars(outOtherVarsSetSPrime, "Unknown variables in SET_SPrime");

  // write set-B equation to HTML file
  auxillaryConditionsFilename := shared.info.fileNamePrefix + "_BoundaryConditionsEquations.html";
  auxillaryEquations := dumpExtractedEquationsToHTML(outBoundaryConditionEquations, "Boundary conditions" + " (" + intString(BackendEquation.getNumberOfEquations(outBoundaryConditionEquations)) + ", " + intString(BackendEquation.equationArraySize(outBoundaryConditionEquations)) + ")");
  System.writeFile(auxillaryConditionsFilename, auxillaryEquations);

  // write set-S' combine set-B and Set-S' equation to HTML file
  intermediateEquationsFilename := shared.info.fileNamePrefix + "_BoundaryConditionIntermediateEquations.html";
  intermediateEquations := dumpExtractedEquationsToHTML(BackendEquation.listEquation(listAppend(failedboundaryConditionEquations, setSPrime_Eq)), "Intermediate equations for unmeasured variables " + " (" + intString(BackendEquation.getNumberOfEquations(BackendEquation.listEquation(listAppend(failedboundaryConditionEquations, setSPrime_Eq)))) + ", " + intString(BackendEquation.equationArraySize(BackendEquation.listEquation(listAppend(failedboundaryConditionEquations, setSPrime_Eq)))) + ")");
  System.writeFile(intermediateEquationsFilename, intermediateEquations);

  VerifySetSPrime(outBoundaryConditionVars, outOtherVarsSetSPrime, outDiffVars, extraVarsinSetSPrime, outBoundaryConditionEquations, outOtherEqnsSetSPrime, shared, listLength(setC), numRelatedBoundaryConditions, true);

  // Data Reconciliation jacobian
  if debug then
    BackendDump.dumpVariables(outDiffVars, "Jacobian_knownVariables");
    BackendDump.dumpVariables(outResidualVars, "Jacobian_outResidualVars");
    BackendDump.dumpVariables(outOtherVars, "Jacobian_outOtherVars");
    BackendDump.dumpEquationArray(outResidualEqns, "Jacobian_ResidualEquation");
    BackendDump.dumpEquationArray(outOtherEqns, "Jacobian_other_Equation");
  end if;

  // Boundary condition jacobian
  if debug then
    BackendDump.dumpVariables(outDiffVars, "Jacobian_knownVariables");
    BackendDump.dumpEquationArray(outBoundaryConditionEquations, "Jacobian_ResidualEquation");
    BackendDump.dumpVariables(outBoundaryConditionVars, "Jacobian_outResidualVars");
    BackendDump.dumpEquationArray(outOtherEqnsSetSPrime, "Jacobian_outOtherEquations");
    BackendDump.dumpVariables(outOtherVarsSetSPrime, "Jacobian_outOtherVars");
  end if;

  /*
    For state Estimation problem, we need to generate two jacobians for Data Reconciliation setC w.r.to setS
    and Boundary condition setB w.r.to setSPrime
  */
  // generate symbolicJacobian matrix F for Data Reconciliation
  (simCodeJacobian, shared) := SymbolicJacobian.getSymbolicJacobian(outDiffVars, outResidualEqns, outResidualVars, outOtherEqns, outOtherVars, shared, outOtherVars, "F", false);

  // generate symbolicJacobian matrix H for boundary conditions
  (simCodeJacobianH, shared) := SymbolicJacobian.getSymbolicJacobian(outDiffVars, outBoundaryConditionEquations, outBoundaryConditionVars, outOtherEqnsSetSPrime, outOtherVarsSetSPrime, shared, outOtherVarsSetSPrime, "H", false);

  // put the jacobian also into shared object
  shared.dataReconciliationData := SOME(BackendDAE.DATA_RECON(symbolicJacobian=simCodeJacobian, setcVars=outResidualVars, datareconinputs=outDiffVars, setBVars= SOME(outBoundaryConditionVars), symbolicJacobianH=SOME(simCodeJacobianH), relatedBoundaryConditions = numRelatedBoundaryConditions));

  // Prepare the final DAE System with Set-C, Set-S, Set-B and Set-S' equations

  // combine set-S and set-SPrime
  setSPrime_Eq := List.unique(listAppend(setSPrime_Eq, failedboundaryConditionEquations));
  setSPrime_Eq := List.unique(listAppend(setSPrime_Eq, setS_Eq));

  // combine set-SPrime with set-C
  allDaeEqs := List.unique(listAppend(setSPrime_Eq, residualEquations));


  //BackendDump.dumpEquationArray(BackendEquation.listEquation(setSPrime_Eq), "SET_SPrime_Updated");
  BackendDump.dumpEquationArray(BackendEquation.listEquation(allDaeEqs), "Final DAE with set-c, set-S and set-SPrime combined");

  paramVars := BackendEquation.equationsVars(BackendEquation.listEquation(allDaeEqs), shared.globalKnownVars);
  setSVars  := BackendEquation.equationsVars(BackendEquation.listEquation(allDaeEqs), currentSystem.orderedVars);
  // combine residual Vars with setSVars
  //setSVars := listAppend(residualVars, setSVars);

  // filter the variables of iterest and intermediate Vars
  (knownVars, setSVars) := List.extractOnTrue(setSVars, BackendVariable.varHasUncertainValueRefine);
  // filter the unmeasured variables and intermediate Vars
  (_, setSVars) := List.extractOnTrue(setSVars, BackendVariable.varHasUncertainValuePropagate);

  // combine unmeasured variables with attribute unreplaceable = true
  setSVars := listAppend(BackendVariable.varList(outBoundaryConditionVars), setSVars);

  BackendDump.dumpVarList(listAppend(setSVars, residualVars), "Intermediate vars in final DAE updated'");
  BackendDump.dumpVarList(paramVars, "parameters in final DAE updated");

  currentSystem := BackendDAEUtil.setEqSystEqs(currentSystem, BackendEquation.listEquation(allDaeEqs));
  currentSystem := BackendDAEUtil.setEqSystVars(currentSystem, BackendVariable.listVar(listAppend(setSVars, residualVars)));
  /* fix issue https://github.com/OpenModelica/OpenModelica/issues/12277
   * the removed equations should be set to empty, otherwise the removed equations
   * will be added to the final DAE system and cause the assertion failure in the data reconciliation problem which should not be the case
  */
  currentSystem.removedEqs :=  BackendEquation.emptyEqns();

  inputVars := BackendVariable.listVar(List.map1(BackendVariable.varList(outDiffVars), BackendVariable.setVarDirection, DAE.INPUT()));
  shared := BackendDAEUtil.setSharedGlobalKnownVars(shared, BackendVariable.mergeVariables(BackendVariable.listVar(paramVars), inputVars));

  if debug then
    BackendDump.dumpVariables(currentSystem.orderedVars, "FinalOrderedVariables");
    BackendDump.dumpEquationArray(currentSystem.orderedEqs, "FinalOrderedEquation");
    BackendDump.dumpVariables(shared.globalKnownVars, "FinalGlobalKnownVars");
  end if;

  // write the list of known variables + unmeasured variables of interest to the csv file with the headers
  if not System.regularFileExists(inDAE.shared.info.fileNamePrefix + "_Inputs.csv") then
    str := "Variable Names,Measured Value-x,HalfWidthConfidenceInterval\n";
    str := dumpToCsv(str, BackendVariable.varList(outDiffVars));
    str := dumpToCsv(str, BackendVariable.varList(outBoundaryConditionVars));
    System.writeFile(shared.info.fileNamePrefix + "_Inputs.csv", str);
  end if;

  // write the list of known variables to the correlation matrix csv file with the headers
  if not System.regularFileExists(inDAE.shared.info.fileNamePrefix + "_Correlation_Inputs.csv") then
    //str := "Variable Names,Measured Value-x,HalfWidthConfidenceInterval\n";
    str := dumpCorrelationVarsToCsv(BackendVariable.varList(outDiffVars));
    str := dumpToCsv(str + "\n", BackendVariable.varList(outDiffVars));
    System.writeFile(shared.info.fileNamePrefix + "_Correlation_Inputs.csv", str);
  end if;

  // write the list of unmeasured variables variables to txt file "XXX_BoundaryConditionVars.txt"
  str := dumpToCsv("", BackendVariable.varList(outBoundaryConditionVars));
  System.writeFile(shared.info.fileNamePrefix + "_BoundaryConditionVars.txt", str);

  // write the new Reconciled vars and equations to .mo File
  modelicaFileName := shared.info.fileNamePrefix + "_Reconciled_tmp";
  modelName := "Reconciled_"+ System.stringReplace(shared.info.fileNamePrefix, ".","_");
  modelicaOutput := "/* This is a Reconciled Model which is generated by the State Estimation extraction algorithm */\n";
  modelicaOutput := modelicaOutput + "model " + modelName;
  // Variables Declaration section
  modelicaOutput := dumpExtractedVars(modelicaOutput, BackendVariable.varList(outDiffVars), "Variables of Interest");
  modelicaOutput := dumpExtractedVars(modelicaOutput, paramVars, "parameters");
  modelicaOutput := dumpResidualVars(modelicaOutput, BackendVariable.varList(outResidualVars), "residualVars");
  modelicaOutput := dumpExtractedVars(modelicaOutput, setSVars, "intermediate variables");

  // Equation Declaration section
  modelicaOutput := modelicaOutput + "\nequation";
  //modelicaOutput := dumpExtractedEquations(modelicaOutput, currentSystem.orderedEqs, "extracted equations");
  modelicaOutput := dumpExtractedEquations(modelicaOutput, BackendEquation.listEquation(residualEquations), "residual equations");
  modelicaOutput := dumpExtractedEquations(modelicaOutput, BackendEquation.listEquation(setSPrime_Eq), "remaining equations in Set-S'");
  modelicaOutput := modelicaOutput + "\nend " + modelName + ";";
  System.writeFile(modelicaFileName + ".mo", modelicaOutput);

  // update the DAE with new system of equations and vars computed by the dataReconciliation extraction algorithm
  outDAE := BackendDAE.DAE({currentSystem}, shared);
end stateEstimation;

protected function isBoundaryConditionVars
  input BackendDAE.Var setSVars;
  input list<BackendDAE.Var> boundaryConditionsVars;
  output Boolean result = false;
algorithm
  //for var in setSVars loop
    if listMember(setSVars, boundaryConditionsVars) then
      result := true;
    end if;
  //end for;
end isBoundaryConditionVars;

protected function dumpFailedBoundaryConditionEquationAndVars
  input list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations;
  input BackendDAE.Variables orderedVars;
  input list<BackendDAE.Var> unmeasuredVariables = {};
  input Boolean stateEstimation = false;
protected
  BackendDAE.Equation failedboundaryConditionEquation;
  Integer count, varIndex;
  list<BackendDAE.Var> varlist;
algorithm
  if stateEstimation then
    print("\nStart of extraction procedure for unmeasured variables of interest\nSet of equations that failed the extraction of set S and that contain an unmeasured variable of interest: ("+ intString(listLength(setBFailedBoundaryConditionEquations)) + ")\n" + UNDERLINE);
  else
    print("\nStart of extraction procedure for boundary conditions\nSet of boundary conditions equations that failed the extraction of set S: ("+ intString(listLength(setBFailedBoundaryConditionEquations)) + ")\n" + UNDERLINE);
  end if;

  count := 1;
  varlist := {};
  for item in listReverse(setBFailedBoundaryConditionEquations) loop
    (varIndex, failedboundaryConditionEquation, _) := item;
    //var := BackendVariable.getVarAt(orderedVars, varIndex);
    varlist := BackendVariable.getVarAt(orderedVars, varIndex) :: varlist;
    print("\n" + intString(count) + ": "  + BackendDump.equationString(failedboundaryConditionEquation));
    count := count + 1;
  end for;
  print("\n");
  if stateEstimation then
    BackendDump.dumpVarList(unmeasuredVariables, "umeasured variables to be computed");
  else
    BackendDump.dumpVarList(listReverse(varlist), "Boundary conditions to be computed");
  end if;
end dumpFailedBoundaryConditionEquationAndVars;

protected function prepareUnmeasuredVariablesEquations
  input list<Integer> unMeasuredEqsLst;
  input ExtAdjacencyMatrix sBltAdjacencyMatrix;
  input list<Integer> knownVars;
  input list<tuple<Integer,Integer>> solvedEqsAndVarsInfo;
  // input list<Integer> boundaryConditionVars;
  input BackendDAE.EquationArray orderedEqs;
  input BackendDAE.Variables orderedVars;
  input array<Integer> mapIncRowEqn;
  input output list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations = {};
  output list<Integer> failedboundaryConditionEquationIndex = {};
protected
  Integer varIndex;
  list<Integer> intermediateVars;
  BackendDAE.Equation unmeasuredEq;
  list<tuple<Integer, BackendDAE.Equation, list<Integer>>> unMeasuredVariablesAndEquations;
algorithm
  for eq in unMeasuredEqsLst loop
    varIndex := getSolvedVariableNumber(eq, solvedEqsAndVarsInfo);
    intermediateVars := getVariablesAfterExtraction({eq}, {}, sBltAdjacencyMatrix);
    intermediateVars := listReverse(List.setDifferenceOnTrue(intermediateVars, knownVars, intEq));
    //print("\n equation No: " + anyString(eq) + "==>" + anyString(varIndex));
    unmeasuredEq := BackendEquation.get(orderedEqs, mapIncRowEqn[eq]);
    setBFailedBoundaryConditionEquations := (varIndex, unmeasuredEq, intermediateVars) :: setBFailedBoundaryConditionEquations;
  end for;
  unMeasuredVariablesAndEquations := {};
  // filter only unmeasured variables of interest and equation
  for item in setBFailedBoundaryConditionEquations loop
    (varIndex, _, _) := item;
    if BackendVariable.varHasUncertainValuePropagate(BackendVariable.getVarAt(orderedVars, varIndex)) then
      unMeasuredVariablesAndEquations := item :: unMeasuredVariablesAndEquations;
    end if;
  end for;
  setBFailedBoundaryConditionEquations := List.unique(unMeasuredVariablesAndEquations);
end prepareUnmeasuredVariablesEquations;


protected function getEBLTEquations
  "returns the E-BLT equations which is basically set-C for the new extraction algorithm"
  input list<Integer> knowns;
  input list<tuple<Integer,Integer>> solvedEqsAndVarsInfo;
  input array<Integer> mapIncRowEqn;
  input BackendDAE.EqSystem currentSystem;
  output list<Integer> ebltequations = {};
protected
  Integer eq, var;
algorithm
  for v in solvedEqsAndVarsInfo loop
    (eq, var) := v;
    if listMember(var, knowns) then
      ebltequations := eq :: ebltequations;
    end if;
  end for;
end getEBLTEquations;

protected function getBindingEquation
  "returns the binding equations"
  input BackendDAE.EqSystem currentSystem;
  input array<Integer> mapIncRowEqn;
  output list<Integer> bindingEquations = {};
protected
  Integer index = 1;
algorithm
  for eq in BackendEquation.equationList(currentSystem.orderedEqs) loop
    if (BackendEquation.isBindingEquation(eq)) then
      bindingEquations := index :: bindingEquations;
    end if;
    index := index + 1;
  end for;
end getBindingEquation;

protected function swapComplexEquationsInSetC
  "work around for condition-1 failed, because complex equations are detected
  in Set-C and it should be swapped with any simple equation in Set-S with procedure = success"
  input output list<Integer> ebltEqsLst;
  input output list<Integer> tempSetS;
  input list<tuple<Integer, list<Integer>>> mappedEbltSetS;
  input BackendDAE.EqSystem currentSystem;
  input array<Integer> mapIncRowEqn;
  output list<BackendDAE.Equation> complexEquationList;
  output list<BackendDAE.Equation> swappedEquationList;
protected
  Integer eqIndex;
  list<Integer> matchedEqsLst;
  BackendDAE.Equation eq, swapEq;
algorithm
  complexEquationList := {};
  swappedEquationList := {};
  for item in mappedEbltSetS loop
    (eqIndex, matchedEqsLst) := item;
    eq := BackendEquation.get(currentSystem.orderedEqs, mapIncRowEqn[eqIndex]);
    if BackendEquation.isComplexEquation(eq) then
      complexEquationList := eq :: complexEquationList;
      // swap complex equation in Set-C with simple equation in Set-S with procedure succeeded
      for index in matchedEqsLst loop
        swapEq := BackendEquation.get(currentSystem.orderedEqs, mapIncRowEqn[index]);
        if not BackendEquation.isComplexEquation(swapEq) then
          ebltEqsLst := List.removeOnTrue(eqIndex, intEq, ebltEqsLst); // remove the complex equation from set-C
          tempSetS := List.removeOnTrue(index, intEq, tempSetS); // remove the simple equation from set-S
          // swap the equations
          tempSetS := eqIndex :: tempSetS; // add the complex equation to set-S
          ebltEqsLst := index :: ebltEqsLst; // add the simple equation to set-C
          swappedEquationList := swapEq :: swappedEquationList;
          break;
        end if;
      end for;
    end if;
  end for;

  if not listEmpty(complexEquationList) then
    BackendDump.dumpEquationArray(BackendEquation.listEquation(listReverse(complexEquationList)), "Warning complex equation detected in Set-C");
    BackendDump.dumpEquationArray(BackendEquation.listEquation(listReverse(swappedEquationList)), "Swapping Equations from Set-S");
  end if;
end swapComplexEquationsInSetC;

protected function traverseEBLTAndExtractSetCAndSetS
  input output BackendDAE.EqSystem currentSystem;
  input list<Integer> ebltEquations;
  input ExtAdjacencyMatrix sBltAdjacencyMatrix;
  input list<Integer> knownVars;
  input list<Integer> boundaryConditionVars;
  input BackendDAE.Variables orderedVars;
  input BackendDAE.EquationArray orderedEqs;
  input array<Integer> mapIncRowEqn;
  input list<tuple<Integer,Integer>> solvedEqsAndVarsInfo;
  input Boolean debug;
  output list<Integer> finalSetS;
  output list<tuple<Integer, list<Integer>>> mappedEbltSetS "eg. {(set-C eq, {Set-S equations})}";
  output Boolean outStatus = false;
  input output list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations "eg: {(varIndex, eq, intemediateVarsInEquation)}";
  input list<Integer> bindingEquations;
  //output list<tuple<Integer, Integer, list<Integer>>> setB;
protected
  list<Integer> intermediateVars, minimalSetS, visitedVars, eqlistToRemove, intermediateVarsInBoundaryConditionEquation;
  Boolean status;
  list<tuple<Integer, Integer>> setB;
  Integer varnumber, eqnumber, boundaryConditionVarIndex;
  BackendDAE.Var var;
  DAE.Exp lhs, rhs;
  BackendDAE.Equation eqn, failedboundaryConditionEquation;
  list<BackendDAE.Equation> newEqnLst;
algorithm
  print("\nExtracting SET-C and SET-S from E-BLT\nProcedure is applied on each equation in the E-BLT\n" + UNDERLINE);
  setB := {};
  eqlistToRemove := {};
  finalSetS := {};
  mappedEbltSetS := {};
  for eq in ebltEquations loop
    intermediateVars := getVariablesAfterExtraction({eq}, {}, sBltAdjacencyMatrix);
    intermediateVars := listReverse(List.setDifferenceOnTrue(intermediateVars, knownVars, intEq));
    dumpSetSTargetEquations(eq, solvedEqsAndVarsInfo, mapIncRowEqn, orderedEqs, orderedVars, ">>>");
    minimalSetS := {};
    visitedVars := {};
    status := true;
    (_, minimalSetS, visitedVars, status, boundaryConditionVarIndex) := extractNewMinimalSetS(intermediateVars, sBltAdjacencyMatrix, knownVars, boundaryConditionVars, orderedVars, orderedEqs, mapIncRowEqn, minimalSetS, visitedVars, solvedEqsAndVarsInfo, status, bindingEquations, true, debug);
    print("\nProcedure " + boolSuccessOrFailed(status) + "\n");
    // mapped Set-S equations for each individual E-BLt Blocks (e.g) {(1, {2, 3, 4})}
    mappedEbltSetS := (eq, listReverse(minimalSetS)) :: mappedEbltSetS;

    // add the equations to final Set-S
    for index in minimalSetS loop
      if not listMember(index, finalSetS) then
        finalSetS := index :: finalSetS;
      end if;
    end for;

    // if status == false, prepare setB = {(var, equation to be removed)}
    if not status then
      varnumber := getSolvedVariableNumber(eq, solvedEqsAndVarsInfo);
      if listEmpty(minimalSetS) then
        minimalSetS := {eq}; // first equation is detected as boundary condition equation
      end if;
      if not listMember(listHead(minimalSetS), eqlistToRemove) then
        eqlistToRemove := listHead(minimalSetS) :: eqlistToRemove;
        setB := (varnumber, listHead(minimalSetS)) :: setB;
        // store the failed boundary conditions equation for D.2 as they will be removed during extraction of set-C and set-S
        if not boundaryConditionVarExist(setBFailedBoundaryConditionEquations, boundaryConditionVarIndex) then
          intermediateVarsInBoundaryConditionEquation := getVariablesAfterExtraction({listHead(minimalSetS)}, {}, sBltAdjacencyMatrix);
          intermediateVarsInBoundaryConditionEquation := listReverse(List.setDifferenceOnTrue(intermediateVarsInBoundaryConditionEquation, knownVars, intEq));
          failedboundaryConditionEquation := BackendEquation.get(orderedEqs, mapIncRowEqn[listHead(minimalSetS)]);
          setBFailedBoundaryConditionEquations := (boundaryConditionVarIndex, failedboundaryConditionEquation, intermediateVarsInBoundaryConditionEquation) :: setBFailedBoundaryConditionEquations;
        end if;
      end if;
    end if;
  end for;

  if not listEmpty(setB) then
    newEqnLst := {};
    for item in listReverse(setB) loop
      (varnumber, eqnumber) := item;
      var := BackendVariable.getVarAt(orderedVars, varnumber);
      lhs := BackendVariable.varExp(var);
      rhs := DAE.Exp.RCONST(real = 0);
      eqn := BackendDAE.EQUATION(lhs, rhs, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_BINDING);
      newEqnLst := eqn :: newEqnLst;
    end for;

    if debug then
      print("\nGenerate Modified Model, For each failed procedure, the equation involving the boundary condition that failed the procedure is replaced by x = 0 where x is the variable of interest of the procedure.\n");
      dumpSetSVarsSolvedInfo(eqlistToRemove, solvedEqsAndVarsInfo, mapIncRowEqn, currentSystem.orderedEqs, currentSystem.orderedVars, "Equations to remove");
      BackendDump.dumpEquationList(newEqnLst, "Equations to add");
    end if;

    eqlistToRemove := List.unique(List.map1r(eqlistToRemove, listGet, arrayList(mapIncRowEqn)));
    currentSystem := deleteEquationsFromEqSyst(currentSystem, eqlistToRemove);
    currentSystem.orderedEqs := BackendEquation.merge(currentSystem.orderedEqs, BackendEquation.listEquation(listReverse(newEqnLst)));
  else
    outStatus := true;
    finalSetS := listReverse(finalSetS);
    mappedEbltSetS := listReverse(mappedEbltSetS);
  end if;

end traverseEBLTAndExtractSetCAndSetS;

protected function ExtractSetSPrime
  input output BackendDAE.EqSystem currentSystem;
  input list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations "eg: {(varIndex, eq, intemediateVarsInEquation)}";
  input ExtAdjacencyMatrix sBltAdjacencyMatrix;
  input list<Integer> knownVars;
  input list<Integer> boundaryConditionVars;
  input BackendDAE.Variables orderedVars;
  input BackendDAE.EquationArray orderedEqs;
  input array<Integer> mapIncRowEqn;
  input list<tuple<Integer,Integer>> solvedEqsAndVarsInfo;
  input list<Integer> bindingEquations;
  input Boolean debug;
  output list<Integer> finalSetS;
  output list<BackendDAE.Equation> failedboundaryConditionEquations;
  output list<BackendDAE.Var> failedboundaryConditionVars;
  output Boolean outStatus = false;
  //output list<tuple<Integer, Integer, list<Integer>>> setB;
protected
  list<Integer> intermediateVars, minimalSetS, visitedVars;
  Boolean status;
  Integer boundaryConditionVarIndex;
  BackendDAE.Equation eq;
algorithm
  print("\nExtract set-S' to compute the boundary conditions\nProcedure is applied on each equation in the failed boundary conditions\n" + UNDERLINE);
  finalSetS := {};
  failedboundaryConditionEquations := {};
  failedboundaryConditionVars := {};
  for items in listReverse(setBFailedBoundaryConditionEquations) loop
    //intermediateVars := getVariablesAfterExtraction({eq}, {}, sBltAdjacencyMatrix);
    (boundaryConditionVarIndex, eq, intermediateVars) := items;
    failedboundaryConditionEquations := eq :: failedboundaryConditionEquations;
    failedboundaryConditionVars := BackendVariable.getVarAt(orderedVars, boundaryConditionVarIndex) :: failedboundaryConditionVars;
    intermediateVars := listReverse(List.setDifferenceOnTrue(intermediateVars, knownVars, intEq));
    //dumpSetSTargetEquations(eq, solvedEqsAndVarsInfo, mapIncRowEqn, orderedEqs, orderedVars, ">>>");
    print("\n" + ">>>" + BackendDump.equationString(eq));
    minimalSetS := {};
    visitedVars := {};
    status := true;
    (_, minimalSetS, visitedVars, status, _) := extractNewMinimalSetS(intermediateVars, sBltAdjacencyMatrix, knownVars, boundaryConditionVars, orderedVars, orderedEqs, mapIncRowEqn, minimalSetS, visitedVars, solvedEqsAndVarsInfo, status, bindingEquations, false, debug);
    print("\nProcedure " + boolSuccessOrFailed(status) + "\n");

    // add the equations to final Set-S
    for index in minimalSetS loop
      if not listMember(index, finalSetS) then
        finalSetS := index :: finalSetS;
      end if;
    end for;

  end for;

  failedboundaryConditionEquations := listReverse(failedboundaryConditionEquations);
  failedboundaryConditionVars := listReverse(failedboundaryConditionVars);

end ExtractSetSPrime;

protected function boundaryConditionVarExist
  input list<tuple<Integer, BackendDAE.Equation, list<Integer>>> setBFailedBoundaryConditionEquations "eg: {(varIndex, eq, intemediateVarsInEquation)}";
  input Integer boundaryConditionVarIndex;
  output Boolean status = false;
protected
  Integer varIndex;
algorithm
  for item in setBFailedBoundaryConditionEquations loop
    (varIndex, _, _) := item;
    if intEq(varIndex, boundaryConditionVarIndex) then
      status:= true;
      break;
    end if;
  end for;
end boundaryConditionVarExist;

protected function boolSuccessOrFailed
  "return success or failed"
  input Boolean status;
  output String outString;
algorithm
  outString := if status then "success" else "failed";
end boolSuccessOrFailed;

protected function extractNewMinimalSetS
  "construct a minimal set-S using recursive algorithm, which are needed to solve intermediate
  variables in set-c and also avoid complication when calculating jacobians"
  input output list<Integer> unknownsInSetC;
  input ExtAdjacencyMatrix sBltAdjacencyMatrix;
  input list<Integer> knownVars;
  input list<Integer> boundaryConditionVars;
  input BackendDAE.Variables orderedVars;
  input BackendDAE.EquationArray orderedEqs;
  input array<Integer> mapIncRowEqn;
  input output list<Integer> minimalSetS;
  input output list<Integer> visitedVars;
  input list<tuple<Integer,Integer>> solvedEqsAndVarsInfo;
  input output Boolean status;
  input list<Integer> bindingEquations;
  input Boolean extractSetCAndSetS;
  input Boolean debug;
  output Integer boundaryConditionVarIndex = -1;
protected
  Integer mappedEq, varIndex;
  BackendDAE.Var var;
  list<Integer> rest, vars, intermediateVars, intermediateVarsInMatchedEquation;
algorithm
  while not listEmpty(unknownsInSetC) loop
    varIndex :: rest := unknownsInSetC;
    visitedVars := varIndex :: visitedVars;
    var := BackendVariable.getVarAt(orderedVars, varIndex);

    // break the loop, when boundary condition detected only for D.1 when extracting setC and setS
    if listMember(varIndex, boundaryConditionVars) and extractSetCAndSetS then
      print("\n"+ ComponentReferenceBasics.printComponentRefStr(var.varName) + " is a boundary condition ---> exit procedure");
      status := false;
      boundaryConditionVarIndex := varIndex;
      break;
    end if;

    mappedEq := getSolvedEquationNumber(varIndex, solvedEqsAndVarsInfo);

    if not listMember(mappedEq, bindingEquations) then
      minimalSetS := mappedEq :: minimalSetS;
      dumpSetSTargetEquations(mappedEq, solvedEqsAndVarsInfo, mapIncRowEqn, orderedEqs, orderedVars, "");
    end if;

    // get intermediate vars in matched equations
    vars := getVariablesAfterExtraction({mappedEq}, {}, sBltAdjacencyMatrix);

    // remove knownVars, already visited vars from intermediate var list
    intermediateVarsInMatchedEquation := List.setDifferenceOnTrue(vars, knownVars, intEq);
    intermediateVars := List.setDifferenceOnTrue(intermediateVarsInMatchedEquation, {varIndex}, intEq);
    intermediateVars := List.setDifferenceOnTrue(intermediateVars, visitedVars, intEq);

    rest := List.setDifferenceOnTrue(rest, visitedVars, intEq);

    // update the intermediate varlist in the loop
    unknownsInSetC := List.unique(listAppend(intermediateVars, rest));

    if debug then
      dumpMininimalExtraction(varIndex, var, mappedEq, mapIncRowEqn, orderedEqs, minimalSetS, intermediateVarsInMatchedEquation, rest, unknownsInSetC, false, visitedVars=visitedVars);
    end if;

  end while;
end extractNewMinimalSetS;

protected function dumpMininimalExtraction
  "dumps the minimal set-S extraction algorithm"
  input Integer varIndex;
  input BackendDAE.Var var;
  input Integer firstMatchedEquation;
  input array<Integer> mapIncRowEqn;
  input BackendDAE.EquationArray orderedEqs;
  input list<Integer> minimalSetS;
  input list<Integer> intermediateVars;
  input list<Integer> rest;
  input list<Integer> V_EQ;
  input Boolean falseBlock;
  input list<Integer> visitedVars = {};
protected
  Integer mappedEq;
  BackendDAE.Equation tmpEq;
algorithm
  if falseBlock then
    print("\nVarIndex           : " + intString(varIndex));
    print("\nVariable Name      : " + ComponentReferenceBasics.printComponentRefStr(var.varName));
    print("\nEquation Not Exist : " + "NIL");
    print("\nRemainingVars      : " + dumplistInteger(rest) + "\n");
  else
    mappedEq := mapIncRowEqn[firstMatchedEquation];
    tmpEq := BackendEquation.get(orderedEqs, mappedEq);
    //print("\n" + "   ("  + intString(mappedEq) + "/"  + intString(firstMatchedEquation)  + "): " + BackendDump.equationString(tmpEq) + "\n");
    print("\nVarIndex                     : " + intString(varIndex));
    print("\nVariable Name                : " + ComponentReferenceBasics.printComponentRefStr(var.varName));
    print("\nEquation Exist               : " + intString(firstMatchedEquation));
    print("\nmappedEquation               : " + intString(mappedEq));
    print("\nMatched Equation             : " + BackendDump.equationString(tmpEq));
    print("\nS'                           : " + dumplistInteger(minimalSetS));
    print("\nUnknowns in matchedEquation  : " + dumplistInteger(intermediateVars));
    print("\nVisited vars                 : " + dumplistInteger(visitedVars));
    print("\nRemaining Vars               : " + dumplistInteger(rest));
    print("\nV_EQ                         : " + dumplistInteger(V_EQ) + "\n");
  end if;
end dumpMininimalExtraction;

protected function dumpResidualVars
  "returns the variables of interest in modelica format"
  input String instring;
  input list<BackendDAE.Var> invar;
  input String comment;
  output String outstring="";
protected
  DAE.ComponentRef cr;
algorithm
  outstring := "\n  //" + comment;
  for var in invar loop
    cr := BackendVariable.varCref(var);
    outstring := outstring + "\n  " + DAEDump.daeTypeStr(var.varType) + " " + System.stringReplace(ComponentReference.crefStr(cr), ".", "_") + ";";
    outstring := System.stringReplace(outstring, "$", "");
  end for;
  outstring := instring+outstring;
end dumpResidualVars;

protected function dumpExtractedVars
  "returns the variables and parameters in set-S in modelica format"
  input String instring;
  input list<BackendDAE.Var> invar;
  input String comment;
  output String outstring="";
protected
  DAE.ComponentRef cr, cr1, creflast;
  Boolean isRec;
  Absyn.Path path;
  list<String> recordvarlist;
algorithm
  outstring := "\n  //"+ comment;
  recordvarlist := {};
  for var in invar loop
    cr := BackendVariable.varCref(var);
    // check for record type variable and extract the path of the record to print in modelica format
    (cr1, isRec) := ComponentReference.crefGetFirstRec(cr);
    if BackendVariable.varHasUncertainValueRefine(var) then
      outstring := outstring + "\n  parameter "  + DAEDump.daeTypeStr(var.varType) + " " + System.stringReplace(ComponentReference.crefStr(cr), ".", "_") + ";";
    elseif BackendVariable.isParam(var) then
      outstring := outstring + "\n  parameter "  + DAEDump.daeTypeStr(var.varType) + " " + System.stringReplace(ComponentReference.crefStr(cr), ".", "_") + " = " + ExpressionDump.printOptExpStr(var.bindExp) +";";
    elseif isRec and not listMember(ComponentReference.crefStr(cr1), recordvarlist) then
      creflast := ComponentReferenceBasics.crefLastCref(cr1);
      path := Types.getRecordPath(ComponentReference.crefType(creflast));
      recordvarlist := ComponentReference.crefStr(cr1) :: recordvarlist;
      outstring := outstring + "\n  "  + AbsynUtil.pathString(path) + " " + System.stringReplace(ComponentReference.crefStr(cr1), ".", "_") + ";";
    elseif not isRec then
      outstring := outstring + "\n  "  + DAEDump.daeTypeStr(var.varType) + " " + System.stringReplace(ComponentReference.crefStr(cr), ".", "_") + ";";
    end if;
  end for;
  outstring := instring+outstring;
end dumpExtractedVars;

protected function dumpExtractedEquations
  "returns the Equation in modelica format"
  input String instring;
  input BackendDAE.EquationArray eqs;
  input String comment;
  output String outstring="";
algorithm
  outstring := "\n  //"+ comment;
  for eq in BackendEquation.equationList(eqs) loop
    outstring := outstring + "\n  " + dumpEquationString(eq) + ";";
  end for;
  outstring := instring+outstring;
end dumpExtractedEquations;

protected function dumpExtractedEquationsToHTML
  "returns the list of set-c equations in html file"
  input BackendDAE.EquationArray eqs;
  input String comment;
  output String outstring="";
algorithm
  if listEmpty(BackendEquation.equationList(eqs)) then
    outstring := "The set of " + comment + " is empty.";
  else
    outstring := "<html>\n<body>\n<h2>" + comment + "</h2>\n<ol>";
    for eq in BackendEquation.equationList(eqs) loop
      outstring := outstring + "\n" + "  <li>" + "(" +  intString(BackendEquation.equationSize(eq)) + "): " + BackendDump.equationString(eq) + " </li>";
    end for;
    outstring := outstring + "\n</ol>\n</body>\n</html>";
  end if;
end dumpExtractedEquationsToHTML;

public function setBoundaryConditionEquationsAndVars
  "Function which iterates shared.globalKnownVars Real parameters and
   check for boundaryCondition vars declared as
   (e.g) parameter Real x = 1  annotation(__OpenModelica_BoundaryCondition = true);
   and add it to the orderedEqs and orderedVars"
  input output BackendDAE.EqSystem currentSystem;
  input output BackendDAE.Shared shared;
  input Boolean debug;
protected
  list<BackendDAE.Equation> eqnLst={};
  list<BackendDAE.Var> daeVarsLst = {};
  list<BackendDAE.Var> updatedGlobalKnownVarsLst = {};
  DAE.Exp lhs, rhs;
  BackendDAE.Equation eqn;
algorithm
  for var in BackendVariable.varList(shared.globalKnownVars) loop
    // check for param Vars, as we are only interested in causality = calculatedParameters
    if BackendVariable.isRealParam(var) and (BackendVariable.hasOpenModelicaBoundaryConditionAnnotation(var) or BackendVariable.varHasUncertainValueRefine(var) or BackendVariable.varHasUncertainValuePropagate(var)) then
      //print("\n knownsVars :" + anyString(var.bindExp));
      lhs := BackendVariable.varExp(var);
      rhs := BackendVariable.varBindExpStartValueNoFail(var);
      eqn := BackendDAE.EQUATION(lhs, rhs, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_BINDING);
      eqnLst := eqn :: eqnLst;
      var := BackendVariable.setVarKind(var, BackendDAE.VARIABLE());
      var := BackendVariable.setBindExp(var, NONE());
      daeVarsLst := var :: daeVarsLst;
    elseif (BackendVariable.isIntParam(var) or BackendVariable.isBoolParam(var)) and BackendVariable.hasOpenModelicaBoundaryConditionAnnotation(var) then
      Error.addMessage(Error.INTERNAL_ERROR, {": Boundary Condition cannot be set on Integer or Boolean parameters: " + ComponentReferenceBasics.printComponentRefStr(var.varName)  + " must be Real, The extraction algorithm will fail"});
      fail();
    else
      updatedGlobalKnownVarsLst := var :: updatedGlobalKnownVarsLst;
      //inDAE.shared := BackendVariable.addGlobalKnownVarDAE(var, inDAE.shared);
    end if;
  end for;

  if debug then
    BackendDump.dumpVarList(daeVarsLst, "boundaryConditionVarsTaggedAsParmeters");
  end if;

  // update the EqSyst with new boundary Conditions vars and equations
  currentSystem := BackendVariable.addVarsDAE(daeVarsLst, currentSystem);
  currentSystem.orderedEqs := BackendEquation.merge(currentSystem.orderedEqs, BackendEquation.listEquation(eqnLst));
  shared := BackendDAEUtil.setSharedGlobalKnownVars(shared, BackendVariable.listVar(updatedGlobalKnownVarsLst));
end setBoundaryConditionEquationsAndVars;

protected function deleteEquationsFromEqSyst
  "deletes the umatched equations from Matching algorithm, the removed equations are part of E_BLT blocks"
  input output BackendDAE.EqSystem currentSystem;
  input list<Integer> eqIndex;
protected
  BackendDAE.EquationArray newOrderedEquationArray;
algorithm
  currentSystem.orderedEqs := BackendEquation.deleteList(currentSystem.orderedEqs, eqIndex);
  //currentSystem.orderedEqs :=BackendEquation.addList(unMatchedEquations, BackendEquation.deleteList(currentSystem.orderedEqs, unMatchedEqsLst));

  // add the new set of equations
  newOrderedEquationArray := BackendEquation.emptyEqns();
  // add the new set of equations to have continuous  indices after deleting the equations
  BackendEquation.addList(BackendEquation.equationList(currentSystem.orderedEqs), newOrderedEquationArray);

  //BackendDump.dumpEquationArray(newOrderedEquationArray, "After new update of equations");
  currentSystem := BackendDAEUtil.setEqSystEqs(currentSystem, newOrderedEquationArray);
end deleteEquationsFromEqSyst;

protected function getBoundaryConditionVariables
  "return the solved variables for equations that are tagged as annotation(__OpenModelica_BoundaryCondition = true)"
  input list<Integer> boundaryConditionEquations;
  input list<tuple<Integer, Integer>> solvedEqsVarInfo;
  output list<Integer> boundaryConditionVariables = {};
protected
  Integer varNumber;
algorithm
  for eq in boundaryConditionEquations loop
    varNumber := getSolvedVariableNumber(eq, solvedEqsVarInfo);
    boundaryConditionVariables := varNumber :: boundaryConditionVariables;
  end for;
end getBoundaryConditionVariables;

protected function getEquationsFromSBLTAndEBLT
  "function which returns the List of Equations from S-BLT and E-BLT"
  input list<Integer> inList;
  input BackendDAE.EquationArray sBLT_Equations;
  input list<tuple<Integer, BackendDAE.Equation>> eBLT_Equations;
  output list<BackendDAE.Equation> outEquationsList = {};
algorithm
  for eqIndex in inList loop
    if eqIndex > 0 then // S-BLT equations
      outEquationsList := BackendEquation.get(sBLT_Equations, eqIndex) :: outEquationsList;
    else
      // negative index, eqs in E-BLT blocks
      outEquationsList := getEquationsFromEBLT(eqIndex, eBLT_Equations) :: outEquationsList;
    end if;
  end for;
  outEquationsList := listReverse(outEquationsList);
end getEquationsFromSBLTAndEBLT;

protected function getEquationsFromEBLT
  "returns the equations from EBLT blocks which has negative index"
  input Integer eBLTIndex;
  input list<tuple<Integer, BackendDAE.Equation>> eBLT_Equations;
  output BackendDAE.Equation outEquations;
protected
  Integer index;
  BackendDAE.Equation eq;
algorithm
  for eqs in eBLT_Equations loop
    (index, eq) := eqs;
    if intEq(eBLTIndex, index) then
      outEquations := eq;
      return;
    end if;
  end for;
  fail();
end getEquationsFromEBLT;

protected function getAbsoluteIndexHelper
  "returns the absolute index of equations, For equations in E-BLT, negative index is returned"
  input list<Integer> inList;
  input array<Integer> mapIncRowEqn;
  output list<Integer> outList = {};
algorithm
  for i in inList loop
    if i > 0 then
      outList := mapIncRowEqn[i] :: outList;
    else
      // equations in E-BLT, have negativeindex
      outList := i :: outList;
    end if;
  end for;
  outList := listReverse(outList);
end getAbsoluteIndexHelper;

protected function dumpSetSTargetEquations
  "dumps set-S equations solved var info along with equations"
  input Integer eq;
  input list<tuple<Integer, Integer>> solvedEqsVarInfo;
  input array<Integer> mapIncRowEqn;
  input BackendDAE.EquationArray orderedEqs;
  input BackendDAE.Variables orderedVars;
  input String heading;
protected
  Integer count = 1, varNumber, mappedEq;
  BackendDAE.Var var;
  BackendDAE.Equation tmpEq;
algorithm
  varNumber := getSolvedVariableNumber(eq, solvedEqsVarInfo);
  var := BackendVariable.getVarAt(orderedVars, varNumber);
  mappedEq := mapIncRowEqn[eq];
  tmpEq := BackendEquation.get(orderedEqs, mappedEq);
  print("\n" + heading + intString(varNumber) + ": "  + ComponentReferenceBasics.printComponentRefStr(var.varName) + ": " + "("  + intString(mappedEq) + "/"  + intString(eq)  + "): " + "(" +  intString(BackendEquation.equationSize(tmpEq)) + "): " + BackendDump.equationString(tmpEq));
  count := count + 1;
end dumpSetSTargetEquations;

protected function dumpSetSVarsSolvedInfo
  "dumps set-S equations solved var info along with equations"
  input list<Integer> tempSetS;
  input list<tuple<Integer, Integer>> solvedEqsVarInfo;
  input array<Integer> mapIncRowEqn;
  input BackendDAE.EquationArray orderedEqs;
  input BackendDAE.Variables orderedVars;
  input String heading;
protected
  Integer count = 1, varNumber, mappedEq;
  BackendDAE.Var var;
  BackendDAE.Equation tmpEq;
algorithm
  if not stringEmpty(heading) then
    print("\n" + heading + ":" + "(" + intString(listLength(tempSetS))  + ")" + "\n============================================================\n");
  end if;
  for eq in tempSetS loop
    varNumber := getSolvedVariableNumber(eq, solvedEqsVarInfo);
    var := BackendVariable.getVarAt(orderedVars, varNumber);
    mappedEq := mapIncRowEqn[eq];
    tmpEq := BackendEquation.get(orderedEqs, mappedEq);
    print("\n" + intString(varNumber) + ": "  + ComponentReferenceBasics.printComponentRefStr(var.varName) + ": " + "("  + intString(mappedEq) + "/"  + intString(eq)  + "): " + "(" +  intString(BackendEquation.equationSize(tmpEq)) + "): "  + BackendDump.equationString(tmpEq));
    count := count + 1;
  end for;
  print("\n\n");
end dumpSetSVarsSolvedInfo;

protected function dumpSetSVars
  "dumps variables involved in set-S equations except parameters and constants"
  input BackendDAE.Variables setSVars;
  input String heading;
protected
  Integer count = 1;
  BackendDAE.Var var;
algorithm
  print("\n" + heading + " (" + intString(BackendVariable.varsSize(setSVars)) + ")\n" + "========================================" + "\n");
  for var in BackendVariable.varList(setSVars) loop
    print("\n" + intString(count) + ": "  + ComponentReferenceBasics.printComponentRefStr(var.varName) + " type: " + DAEDump.daeTypeStr(var.varType));
    count := count + 1;
  end for;
  print("\n\n");
end dumpSetSVars;

public function dumplistInteger
  input list<Integer> inlist;
  output String outstring;
protected
  list<String> s;
algorithm
  s := List.map(inlist, intString);
  outstring := stringDelimitList(s, ", ");
  outstring := stringAppendList({"{",outstring,"}"});
end dumplistInteger;

public function getSolvedVariableNumber
  "returns solvedvars based on the equation "
  input Integer eqnumber;
  input list<tuple<Integer, Integer>> inlist;
  output Integer solvedvar;
protected
  Integer solvedeq;
algorithm
  for var in inlist loop
    (solvedeq, solvedvar):=var;
    if intEq(eqnumber, solvedeq) then
      return;
    end if;
  end for;
  fail();
end getSolvedVariableNumber;

public function getSolvedEquationNumber
  "returns solvedeqs based on the variables "
  input Integer varnumber;
  input list<tuple<Integer, Integer>> inlist;
  output Integer solvedeq;
protected
  Integer solvedvar;
algorithm
  for var in inlist loop
    (solvedeq, solvedvar) := var;
    if intEq(varnumber, solvedvar) then
      return;
    end if;
  end for;
  fail();
end getSolvedEquationNumber;

public function getSolvedEquationAndVarsInfo
  "returns the solvedEquationsandVarsInfo from the matching algorithm
  eg:{(1,3),(2,4)}"
  input array<Integer> v;
  output list<tuple<Integer,Integer>> eqvarlist={};
  output list<Integer> solvedEqLst ={};
protected
  Integer count=1;
algorithm
  for i in v loop
    eqvarlist:=(i,count)::eqvarlist;
    solvedEqLst := i :: solvedEqLst;
    count:=count+1;
  end for;
end getSolvedEquationAndVarsInfo;

protected function getVariablesBlockCategories
  "Returns a list with the indexes of all variables in variableIndexList
   knowns = uncertain attribute set to Real Q1(uncertain=Uncertainty.refine);
   boundaryConditionVars = Real q0 = 100 annotation(__OpenModelica_BoundaryCondition = true);
   exactEquationVars = remanining variables and annotation(__OpenModelica_BoundaryCondition = false) "
  input BackendDAE.Variables allVariables;
  input list<Integer> variableIndexList;
  output list<Integer> knowns = {};
  output list<Integer> boundaryConditionVars = {};
  output list<Integer> exactEquationVars = {};
  output list<Integer> unMeasuredVariablesOfInterest = {};
protected
  BackendDAE.Var var;
algorithm
  for index in variableIndexList loop
    var := BackendVariable.getVarAt(allVariables, index);
    //print("\n name :" +  ComponentReferenceBasics.printComponentRefStr(var.varName) + " => " + anyString(var.comment));
    if BackendVariable.varHasUncertainValueRefine(BackendVariable.getVarAt(allVariables, index)) then
      knowns := index :: knowns;
    elseif BackendVariable.hasOpenModelicaBoundaryConditionAnnotation(var) then
      boundaryConditionVars := index :: boundaryConditionVars;
    else
      exactEquationVars := index :: exactEquationVars;
    end if;
    // check for uncertain = uncertanity.propagate, as variable can be both boundary condition and unmeasured variables of interest
    if BackendVariable.varHasUncertainValuePropagate(BackendVariable.getVarAt(allVariables, index)) then
      unMeasuredVariablesOfInterest := index :: unMeasuredVariablesOfInterest;
    end if;
  end for;
end getVariablesBlockCategories;

public function getEquationsTaggedApproximatedOrBoundaryCondition
  "return equations indexes which are tagged approximated = true or boundaryConditions = true"
  input list<BackendDAE.Equation> eqs;
  input Integer index;
  output list<Integer> approximatedEquations = {};
  output list<Integer> boundaryConditionEquations = {};
protected
  Boolean isApproximateEquations, isConstantEquations;
  Integer i;
algorithm
  i := index;
  for eq in eqs loop
    (isApproximateEquations, isConstantEquations) := isEquationTaggedApproximatedOrBoundaryCondition(eq);
    if isApproximateEquations then
      approximatedEquations := i :: approximatedEquations;
    elseif isConstantEquations then
      boundaryConditionEquations := i :: boundaryConditionEquations;
    end if;
    i := i +1;
  end for;
end getEquationsTaggedApproximatedOrBoundaryCondition;

protected function isEquationTaggedApproximatedOrBoundaryCondition
  input BackendDAE.Equation eqn;
  output Boolean approximatedEquations;
  output Boolean boundaryConditionEquations;
algorithm
  (approximatedEquations, boundaryConditionEquations) := match eqn
    local
      list<SCode.Comment> comment;
      Boolean isApproximatedEquation, isboundaryConditionEquations;
    case BackendDAE.EQUATION(source=DAE.SOURCE(comment=comment))
      algorithm
        (isApproximatedEquation, isboundaryConditionEquations) := isEquationTaggedApproximatedOrBoundaryConditionHelper(comment);
      then
        (isApproximatedEquation, isboundaryConditionEquations);
    case _ then (false, false);
  end match;
end isEquationTaggedApproximatedOrBoundaryCondition;

protected function isEquationTaggedApproximatedOrBoundaryConditionHelper
  input list<SCode.Comment> commentIn;
  output Boolean approximatedEquations;
  output Boolean boundaryConditionEquations;
algorithm
  (approximatedEquations, boundaryConditionEquations) := matchcontinue commentIn
    local
      list<SCode.Comment> t;
      Boolean isApproximatedEquation, isboundaryConditionEquation;
      list<SCode.SubMod> subModLst;
    case {} then (false, false);
    case SCode.COMMENT(annotation_=SOME(SCode.ANNOTATION(SCode.MOD(subModLst=subModLst))))::t
      algorithm
        isApproximatedEquation := List.any(subModLst, isEquationTaggedApproximated) or isEquationTaggedApproximatedOrBoundaryConditionHelper(t);
        isboundaryConditionEquation := List.any(subModLst, isEquationTaggedBoundaryCondition) or isEquationTaggedApproximatedOrBoundaryConditionHelper(t);
      then
        (isApproximatedEquation, isboundaryConditionEquation);
    case _::t
      algorithm
        (isApproximatedEquation, isboundaryConditionEquation) := isEquationTaggedApproximatedOrBoundaryConditionHelper(t);
      then
        (isApproximatedEquation, isboundaryConditionEquation);
  end matchcontinue;
end isEquationTaggedApproximatedOrBoundaryConditionHelper;

protected function isEquationTaggedApproximated
  "return true if __OpenModelica_ApproximatedEquation = true else false "
  input SCode.SubMod m;
  output Boolean approximatedEquations;
algorithm
  approximatedEquations := match m
    case SCode.NAMEMOD("__OpenModelica_ApproximatedEquation", SCode.MOD(binding = SOME(Absyn.BOOL(true)))) then true;
    else false;
  end match;
end isEquationTaggedApproximated;

protected function isEquationTaggedBoundaryCondition
  "return true if __OpenModelica_BoundaryCondition = true else false "
  input SCode.SubMod m;
  output Boolean boundaryCondition;
algorithm
  boundaryCondition := match m
    case SCode.NAMEMOD("__OpenModelica_BoundaryCondition", SCode.MOD(binding = SOME(Absyn.BOOL(true)))) then true;
    else false;
  end match;
end isEquationTaggedBoundaryCondition;

public function getSBLTAdjacencyMatrix
  input BackendDAE.AdjacencyMatrix adjacencyMatrix;
  output ExtAdjacencyMatrix extAdjacencyMatrix = {};
protected
  Integer count = 1;
algorithm
  for vars in adjacencyMatrix loop
    extAdjacencyMatrix := (count, vars) :: extAdjacencyMatrix;
    count := count + 1;
  end for;
  extAdjacencyMatrix := listReverse(extAdjacencyMatrix);
end getSBLTAdjacencyMatrix;

/*
 Block Target Alogrithm
*/

/* ### End of Block-target Algorithm functions ### */

/*
  finding PredecessorBlocks Algorithm
*/

protected
/* end of finding PredecessorBlocks Algorithm */

public function getVariablesAfterExtraction
  "returns all the Variables found in SET-C and SET-S which are part of BLT
   Note: This list will not contains parameters and record Constructors"
  input list<Integer> setc;
  input list<Integer> sets;
  input ExtAdjacencyMatrix mext;
  output list<Integer> finalvars={};
protected
  list<Integer> fulleqs, vars;
  Integer eq;
algorithm
  fulleqs := listAppend(setc, sets);
  for i in fulleqs loop
    for j in mext loop
      (eq, vars) := j;
      if intEq(i, eq) then
        for k in vars loop
          finalvars := k:: finalvars;
        end for;
      end if;
    end for;
  end for;
  finalvars := List.unique(finalvars);
  //print("\n check extraction =>:" + anyString(finalvars) + "length is:"+ anyString(listLength(finalvars)));
end getVariablesAfterExtraction;

protected function VerifySetSPrime
  input BackendDAE.Variables boundaryConditionsVars;
  input BackendDAE.Variables intermediateVars;
  input BackendDAE.Variables knownVars;
  input list<BackendDAE.Var> extraVarsinSetSPrime;
  input BackendDAE.EquationArray boundaryConditionsEquations;
  input BackendDAE.EquationArray intermediateEquations;
  input BackendDAE.Shared shared;
  input Integer auxillaryEquations;
  input Integer numRelatedBoundaryConditions;
  input Boolean stateEstimation;
protected
  Integer eqSize, varSize, count, extraVarLength;
  String condition5, msg;
algorithm
  eqSize := intAdd(BackendEquation.equationArraySize(boundaryConditionsEquations), BackendEquation.equationArraySize(intermediateEquations));
  varSize := intAdd(listLength(BackendVariable.varList(boundaryConditionsVars)), listLength(BackendVariable.varList(intermediateVars)));
  if not intEq(eqSize, varSize) then
    condition5 := "Set-S' has " + intString(eqSize) + " equations and " + intString(varSize) + " variables";
    msg := "Boundary condition(s) ";
    for var in BackendVariable.varList(boundaryConditionsVars) loop
      msg := msg + BackendDump.varStringShort(var) + ",";
    end for;
    msg := msg + " cannot be computed from the variables of interest only. They must be computed also from boundary conditions(s) ";
    extraVarLength := listLength(extraVarsinSetSPrime);
    count := 1;
    for var in extraVarsinSetSPrime loop
      if intEq(count, extraVarLength) then
        msg := msg + BackendDump.varStringShort(var) + ".";
      else
        msg := msg + BackendDump.varStringShort(var) + ",";
      end if;
      count := count + 1;
    end for;
    Error.addMessage(Error.INTERNAL_ERROR, {": " + msg + " Therefore, the problem is ill-posed regarding the computation of boundary conditions from the variables of interest only."});
    if stateEstimation then
      generateCompileTimeHtmlReport(shared, "", intString(BackendEquation.equationArraySize(boundaryConditionsEquations)), intString(listLength(BackendVariable.varList(knownVars))), condition5 = msg + " Therefore, the problem is ill-posed regarding the computation of unmeasured variables of interest from the variables of interest only.", boundaryCondition = false, stateEstimation = true, setC= auxillaryEquations, numRelatedBoundaryConditions = numRelatedBoundaryConditions);
    else
      generateCompileTimeHtmlReport(shared, "", intString(BackendEquation.equationArraySize(boundaryConditionsEquations)), intString(listLength(BackendVariable.varList(knownVars))), condition5 = msg + " Therefore, the problem is ill-posed regarding the computation of boundary conditions from the variables of interest only.", boundaryCondition = true, stateEstimation = false, setC= auxillaryEquations, numRelatedBoundaryConditions = numRelatedBoundaryConditions);
    end if;
    fail();
  end if;
end VerifySetSPrime;

protected function VerifyDataReconciliation
  input list<Integer> setc;
  input list<Integer> sets;
  input list<Integer> knowns;
  input list<Integer> unknowns;
  input ExtAdjacencyMatrix mExt;
  input list<tuple<Integer,Integer>> solvedvar;
  input list<Integer> constantvars;
  input list<Integer> approximatedEquations;
  input BackendDAE.Variables allVars;
  input BackendDAE.EquationArray allEqs;
  input array<Integer> mapIncRowEqn;
  input BackendDAE.Variables outsetS_vars;
  input list<BackendDAE.Equation> outsetS_eq;
  input BackendDAE.Shared shared;
  input list<Integer> mappedSetC = {};
  input list<Integer> mappedSetS = {};
  input Integer unMeasuredVariablesOfInterest = 0;
protected
  list<Integer> matchedeq, matchedknownssetc, matchedunknownssetc, matchedknownssets, matchedunknownssets;
  list<Integer> tmplist1, tmplist2, tmplist3, tmplist1sets;
  list<Integer> tmplistvar1, tmplistvar2, tmplistvar3;
  String str, resstr, condition1, condition2, condition3, condition4, condition5, auxilliaryConditions, varsToReconcile;
  list<BackendDAE.Var> var;
  Boolean rule2 = true;
  list<BackendDAE.Equation> condition1_eqs;
algorithm

  print("\n\nAutomatic Verification Steps of DataReconciliation Algorithm"+ "\n" + UNDERLINE + "\n");

  var := List.map1r(listReverse(knowns), BackendVariable.getVarAt, allVars);
  BackendDump.dumpVarList(var, "knownVariables:"+ dumplistInteger(listReverse(knowns)));
  print("-SET_C:"+ dumplistInteger(mappedSetC)+ "\n" + "-SET_S:" + dumplistInteger(mappedSetS) +"\n\n");

  auxilliaryConditions := intString(listLength(mappedSetC));
  varsToReconcile := intString(listLength(knowns));

  //Condition-1
  condition1 := "Condition-1 \"SET_C and SET_S must not have no equations in common\"";
  print(condition1 + "\n" + UNDERLINE + "\n");
  matchedeq := List.intersectionOnTrue(mappedSetC, mappedSetS, intEq);

  if listEmpty(matchedeq) then
    print("-Passed\n\n");
  else
    print("-Failed\n");
    condition1_eqs := List.map1r(matchedeq, BackendEquation.get, allEqs);
    BackendDump.dumpEquationList(condition1_eqs, "Sets C and S have equations in common" + dumplistInteger(matchedeq));
    Error.addMessage(Error.INTERNAL_ERROR, {": Condition 1-Failed: SET_C and SET_S must not have no equations in common: The data reconciliation problem is ill-posed"});
    generateCompileTimeHtmlReport(shared, "Internal Error: Condition 1-Failed: \"SET_C and SET_S must not have no equations in common\": The data reconciliation problem is ill-posed", auxilliaryConditions, varsToReconcile, condition1=("Sets C and S have equations in common", condition1_eqs), unMeasuredVariables = unMeasuredVariablesOfInterest);
    fail();
  end if;

  (matchedknownssetc, matchedunknownssetc) := getVariableOccurence(setc, mExt, knowns);
  (matchedknownssets, matchedunknownssets) := getVariableOccurence(sets, mExt, knowns);

  // Condition -2
  condition2 := "Condition-2 \"All variables of interest must be involved in SET_C or SET_S\"";
  print(condition2 +  "\n" + UNDERLINE + "\n");
  (tmplist1, tmplist2, tmplist3) := List.intersection1OnTrue(matchedknownssetc, knowns, intEq);

  if listEmpty(tmplist3) then
    print("-Passed\n");
    BackendDump.dumpVarList(List.map1r(tmplist1, BackendVariable.getVarAt, allVars), "-SET_C has all known variables:" + dumplistInteger(tmplist1));
   // check in sets
  elseif not listEmpty(tmplist3) then
    (tmplist1sets, tmplist2, _) := List.intersection1OnTrue(tmplist3, matchedknownssets, intEq);
    if not listEmpty(tmplist2) then
      str := dumplistInteger(tmplist2);
      print("-Failed\n");
      BackendDump.dumpVarList(List.map1r(tmplist2, BackendVariable.getVarAt, allVars), "knownVariables not Found:" + dumplistInteger(tmplist2));
      Error.addMessage(Error.INTERNAL_ERROR, {": Condition 2-Failed: All variables of interest must be involved in Set-C or Set-S: The data reconciliation problem is ill-posed"});
      rule2 := false;
      str := dumpToCsv("", List.map1r(tmplist2, BackendVariable.getVarAt, allVars));
      System.writeFile(shared.info.fileNamePrefix + "_NonReconcilcedVars.txt", str);
      //generateCompileTimeHtmlReport(shared, "Condition 2-Failed: \"All variables of interest must be involved in SET_C or SET_S\": The data reconciliation problem is ill-posed", condition2 = ("Sets C and S does not have the following known variables", List.map1r(tmplist2, BackendVariable.getVarAt, allVars)));
      //fail();
    end if;
    if (rule2) then
      print("-Passed\n");
    end if;
    BackendDump.dumpVarList(List.map1r(tmplist1, BackendVariable.getVarAt, allVars), "-SET_C has known variables:" + dumplistInteger(tmplist1));
    BackendDump.dumpVarList(List.map1r(tmplist1sets, BackendVariable.getVarAt, allVars), "-SET_S has known variables:" + dumplistInteger(tmplist1sets));
  end if;

  //Condition-3
  condition3 := "Condition-3 \"SET_C equations must be strictly less than Variable of Interest\"";
  print(condition3 + "\n" + UNDERLINE + "\n");

  if (listLength(setc) < listLength(knowns) and not listEmpty(setc)) then
    print("-Passed"+ "\n" + "-SET_C contains:" + intString(listLength(setc)) + " equations < " + intString(listLength(knowns))+" known variables\n\n");
  else
    condition3 := "Set-C has " + intString(listLength(setc)) + " equations and " + intString(listLength(knowns)) + " variables to be reconciled";
    resstr := "-Failed" + "\n" + "-" + condition3 + "\n\n";
    print(resstr);
    Error.addMessage(Error.INTERNAL_ERROR, {": Condition 3-Failed: The number of auxiliary conditions must be strictly less than the number of variables to be reconciled. The data reconciliation problem is ill-posed"});
    if listEmpty(setc) then
      condition3 := "<b>User Error:</b> Condition 7 failed: \"The set of auxiliary conditions is empty.\" The data reconciliation problem is ill-posed";
      generateCompileTimeHtmlReport(shared, "", auxilliaryConditions, varsToReconcile, condition3 = condition3, unMeasuredVariables = unMeasuredVariablesOfInterest);
    else
      generateCompileTimeHtmlReport(shared, "<b>User Error:</b> Condition 3-Failed: \"The number of auxiliary conditions must be strictly less than the number of variables to be reconciled.\": The data reconciliation problem is ill-posed",auxilliaryConditions, varsToReconcile, condition3 = condition3, unMeasuredVariables = unMeasuredVariablesOfInterest);
    end if;
    fail();
  end if;

  //Condition-4
  condition4 := "Condition-4 \"SET_S should contain all intermediate variables involved in SET_C\"";
  print(condition4 + "\n" + UNDERLINE + "\n");
  (tmplistvar1, tmplistvar2, tmplistvar3) := List.intersection1OnTrue(matchedunknownssetc, matchedunknownssets, intEq);

  if listEmpty(matchedunknownssetc) then
    print("-Passed"+"\n"+"-SET_C contains No Intermediate Variables\n\n");
    return;
  else
    BackendDump.dumpVarList(List.map1r(matchedunknownssetc, BackendVariable.getVarAt, allVars), "-SET_C has intermediate variables:" + dumplistInteger(matchedunknownssetc));

    if listEmpty(tmplistvar2) then
      BackendDump.dumpVarList(List.map1r(tmplistvar1, BackendVariable.getVarAt, allVars), "-SET_S has intermediate variables involved in SET_C:" + dumplistInteger(tmplistvar1));
      print("-Passed\n\n");
    else
      BackendDump.dumpVarList(List.map1r(tmplistvar2, BackendVariable.getVarAt, allVars), "-SET_S does not have intermediate variables involved in SET_C:" + dumplistInteger(tmplistvar2));
      Error.addMessage(Error.INTERNAL_ERROR, {": Condition 4-Failed: SET_S should contain all intermediate variables involved in SET_C: The data reconciliation problem is ill-posed"});
      generateCompileTimeHtmlReport(shared, "<b>Internal Error:</b> Condition 4-Failed: \"SET_S should contain all intermediate variables involved in SET_C\": The data reconciliation problem is ill-posed", auxilliaryConditions, varsToReconcile, condition4 = ("Set-S does not have intermediate variables involved in Set-C", List.map1r(tmplistvar2, BackendVariable.getVarAt, allVars)), unMeasuredVariables = unMeasuredVariablesOfInterest);
      fail();
    end if;
  end if;

  //Condition-5
  condition5 := "Condition-5 \"SET_S should be square\"";
  print(condition5 + "\n" + UNDERLINE + "\n");

  if(listEmpty(outsetS_eq)) then
    print("-Passed"+"\n"+"-SET_S contains 0 intermediate variables and 0 equations\n\n");
    return;
  else
    //BackendEquation.equationArraySize(inEqns)
    //BackendEquation.equationArraySize(BackendEquation.listEquation(outsetS_eq));
    if(BackendEquation.equationArraySize(BackendEquation.listEquation(outsetS_eq)) == listLength(BackendVariable.varList(outsetS_vars))) then
      print("-Passed" + "\n "+ "Set_S has " + intString(listLength(sets)) + " equations and " + intString(listLength(BackendVariable.varList(outsetS_vars))) + " variables\n\n");
    else
      condition5 := "Set-S has " + intString(BackendEquation.equationArraySize(BackendEquation.listEquation(outsetS_eq))) + " equations and " + intString(listLength(BackendVariable.varList(outsetS_vars))) + " variables";
      print("-Failed" + "\n "+ condition5 + "\n\n");
      Error.addMessage(Error.INTERNAL_ERROR, {": Condition 5-Failed: Set_S should be square: The data reconciliation problem is ill-posed"});
      generateCompileTimeHtmlReport(shared, "<b>Internal Error:</b> Condition 5-Failed: \"Set_S should be square\": The data reconciliation problem is ill-posed", auxilliaryConditions, varsToReconcile, condition5 = condition5, unMeasuredVariables = unMeasuredVariablesOfInterest);
      fail();
    end if;
  end if;
end VerifyDataReconciliation;

protected function generateCompileTimeHtmlReport
  "generate html report for internal errors reported during verification of extraction algorithm"
  input BackendDAE.Shared shared;
  input String conditions;
  input String auxilliaryConditions;
  input String varsToReconcile;
  input tuple<String, list<BackendDAE.Equation>> condition1 = ("", {});
  input tuple<String, list<BackendDAE.Var>> condition2 = ("", {});
  input String condition3 = "";
  input tuple<String, list<BackendDAE.Var>> condition4 = ("", {});
  input String condition5 = "";
  input Boolean boundaryCondition = false;
  input Boolean stateEstimation = false;
  input Integer setC = 0;
  input Integer numRelatedBoundaryConditions = 0;
  input Integer unMeasuredVariables = 0;
protected
  String data, condition1_msg, condition4_msg;
  list<BackendDAE.Equation> condition1_eqs;
  list<BackendDAE.Var> condition4_vars;
algorithm
    if boundaryCondition then
      data := "<html> \n <head> <h1> Boundary Condition Report</h1></head> \n <body> \n <h2> Overview: </h2> \n";
    else
      data := "<html> \n <head> <h1> Data Reconciliation Report</h1></head> \n <body> \n <h2> Overview: </h2> \n";
    end if;
    data := data + "<table> \n <tr> \n <th align=right> Model file: </th> \n";
    data := data + "<td>"+ shared.info.fileNamePrefix + ".mo" + "</td>\n</tr>\n";
    data := data + " <tr> \n <th align=right> Model name: </th>\n";
    data := data + "<td>" + shared.info.fileNamePrefix + "</td>\n</tr>\n";
    data := data + "<tr> \n <th align=right> Generated: </th>\n";
    data := data + "<td>" + System.getCurrentTimeStr() + "<b> by OpenModelica " + Settings.getVersionNr() + "</b>" + "</td>\n</tr>\n <table>\n";
    data := data + "<h2> Analysis: </h2>\n<table>";
    if boundaryCondition then
      data := data + "<tr>\n <th align=right> Number of boundary conditions: </th> \n <td>" + auxilliaryConditions + "</td>\n</tr>\n";
      data := data + "<tr>\n <th align=right> Number of measured variables: </th> \n <td>" + varsToReconcile + "</td>\n</tr>\n</table>";
    else
      // stateEstimation and data Reconciliation
      data := data + "<tr>\n <th align=right> Number of auxiliary conditions: </th> \n <td>" + intString(setC) + "</td>\n</tr>\n";
      data := data + "<tr>\n <th align=right> Number of measured variables: </th> \n <td>" + varsToReconcile + "</td>\n</tr>\n";
      data := data + "<tr>\n <th align=right> Number of unmeasured variables: </th> \n <td>" + intString(unMeasuredVariables) + "</td>\n</tr>\n";
      data := data + "<tr>\n <th align=right> Number of related boundary conditions: </th> \n <td>" + intString(numRelatedBoundaryConditions) + "</td>\n</tr>\n</table>";
    end if;

    if boundaryCondition then
      data := data + "<h3> <a href=" + shared.info.fileNamePrefix + "_BoundaryConditionsEquations.html target=_blank> Boundary conditions </a> </h3>";
      data := data + "<h3> <a href=" + shared.info.fileNamePrefix + "_BoundaryConditionIntermediateEquations.html target=_blank> Intermediate equations </a> </h3>";
    else
      // stateEstimation and data Reconciliation
      //data := data + "<h3> <a href=" + shared.info.fileNamePrefix + "_AuxiliaryConditions.html target=_blank> Auxiliary conditions </a> </h3>";
      data := data + "<h3> <a href=" + shared.info.fileNamePrefix + "_IntermediateEquations.html target=_blank> Intermediate equations for measured variables </a> </h3>";
      if (numRelatedBoundaryConditions > 0) then
        data := data + "<h3> <a href=" + shared.info.fileNamePrefix + "_BoundaryConditionsEquations.html target=_blank> Boundary conditions </a> </h3>";
        data := data + "<h3> <a href=" + shared.info.fileNamePrefix + "_BoundaryConditionIntermediateEquations.html target=_blank> Intermediate equations for unmeasured variables </a> </h3>";
      end if;
    end if;
    data := data + "<h3> Errors: </h3> " + "\n <p>" + conditions + "</p>" + "\n";

    // condition-1
    (condition1_msg, condition1_eqs) := condition1;
    if not listEmpty(condition1_eqs) then
      data := data + "<p>" + condition1_msg + "\n <ol>";
      for eq in condition1_eqs loop
        data := data + "\n" + "  <li>" + BackendDump.equationString(eq) + " </li>";
      end for;
      data := data + "\n</ol> \n</p>";
    end if;

    //// condition-2
    // (condition2_msg, condition2_vars) := condition2;
    // if not listEmpty(condition2_vars) then
    //   data := data + "<p>" + condition2_msg + "\n <ol>";
    //   for var in condition2_vars loop
    //     data := data + "\n <li>" + BackendDump.varStringShort(var) + "</li>";
    //   end for;
    //   data := data + "\n</ol>";
    // end if;

    // condition-3
    if not stringEmpty(condition3) then
      data := data + "<p>" + condition3 + "</p>";
    end if;

    //condition-4
    (condition4_msg, condition4_vars) := condition4;
    if not listEmpty(condition4_vars) then
      data := data + "<p>" + condition4_msg + "\n <ol>";
      for var in condition4_vars loop
        data := data + "\n <li>" + BackendDump.varStringShort(var) + "</li>";
      end for;
      data := data + "\n</ol>";
    end if;

    // condition-5
    if not stringEmpty(condition5) then
      data := data + "<p>" + condition5 + "</p>";
    end if;

    data := data + "\n</html>";
    if boundaryCondition then
      System.writeFile(shared.info.fileNamePrefix + "_BoundaryConditions.html", data);
    else
      System.writeFile(shared.info.fileNamePrefix + ".html", data);
    end if;
end generateCompileTimeHtmlReport;

public function getVariableOccurence
  "return list of knowns and unknowns variables from set-C or Set-S"
  input list<Integer> setCOrSetS;
  input ExtAdjacencyMatrix mext;
  input list<Integer> knowns;
  output list<Integer> knownvariables={};
  output list<Integer> unknownvariables={};
protected
  list<Integer> vars;
  Integer eq;
algorithm
  for i in setCOrSetS loop
    for j in mext loop
      (eq, vars) := j;
      if intEq(i, eq) then
         /*print("\n Equations matched=>");
         print(anyString(eq));
         print("=>");
         print(anyString(vars));*/
        for var in vars loop
          if listMember(var, knowns) then
            knownvariables := var :: knownvariables;
          else
            unknownvariables := var :: unknownvariables;
          end if;
        end for;
      end if;
    end for;
  end for;
  knownvariables := List.unique(knownvariables);
  unknownvariables := List.unique(unknownvariables);
end getVariableOccurence;

/* function which dumps the variable names to csv file */
public function dumpToCsv
  input String instring;
  input list<BackendDAE.Var> invar;
  output String outstring="";
protected
  DAE.ComponentRef cr;
algorithm
  for i in invar loop
    cr := BackendVariable.varCref(i);
    outstring := outstring + ComponentReference.crefStr(cr) + "\n";
  end for;
  outstring := instring+outstring;
end dumpToCsv;

/* function which dumps the variable names to csv file */
public function dumpCorrelationVarsToCsv
  input list<BackendDAE.Var> invar;
  output String outstring="";
protected
  DAE.ComponentRef cr;
  String str = "Sxij,";
algorithm
  for i in invar loop
    cr := BackendVariable.varCref(i);
    outstring := outstring + ComponentReference.crefStr(cr) + ",";
  end for;
  outstring := str + outstring;
end dumpCorrelationVarsToCsv;

/* function which dumps non reconciledVars failing for condition -2 to a log file*/

protected function crefModelicaStr
  "the variable name with _ instead of ., same as in dumpExtractedVars; a record
  is declared as a whole, so its fields are accessed with ., e.g. a_b_rec.field"
  input DAE.ComponentRef cr;
  input Integer dummy;
  output String str;
protected
  DAE.ComponentRef rec;
  Boolean isRec;
algorithm
  (rec, isRec) := ComponentReference.crefGetFirstRec(cr);
  if isRec and not ComponentReferenceBasics.crefEqual(rec, cr) then
    str := System.stringReplace(ComponentReferenceBasics.printComponentRefStr(rec), ".", "_") + "."
      + ComponentReferenceBasics.printComponentRefStr(ComponentReference.crefStripPrefix(cr, rec));
  else
    str := System.stringReplace(ComponentReferenceBasics.printComponentRefStr(cr), ".", "_");
  end if;
end crefModelicaStr;

protected function expModelicaStr
  input DAE.Exp exp;
  output String str = ExpressionDump.printExp2Str(exp, "", SOME((crefModelicaStr, 0)), NONE());
end expModelicaStr;

protected function dumpEquationString "Helper function to e.g. dump equations"
  input BackendDAE.Equation inEquation;
  output String outString;
algorithm
  outString := match inEquation
    local
      String s1, s2, s3, res;
      DAE.Exp e1, e2, e, start, stop, iter;
      list<DAE.Exp> expl;
      DAE.ComponentRef cr;
      BackendDAE.Equation eqn;
      BackendDAE.WhenEquation weqn;
      DAE.Algorithm alg;
      DAE.ElementSource source;
      list<list<BackendDAE.Equation>> eqnstrue;
      list<BackendDAE.Equation> eqnsfalse, eqns;
    case BackendDAE.EQUATION(exp = e1, scalar = e2)
      algorithm
        s1 := expModelicaStr(e1);
        s2 := expModelicaStr(e2);
        res := stringAppendList({s1," = ",s2});
      then
        res;
    case BackendDAE.COMPLEX_EQUATION(left = e1, right = e2)
      algorithm
        s1 := expModelicaStr(e1);
        s2 := expModelicaStr(e2);
        res := stringAppendList({s1," = ",s2});
      then
        res;
    case BackendDAE.ARRAY_EQUATION(left = e1, right = e2)
      algorithm
        s1 := expModelicaStr(e1);
        s2 := expModelicaStr(e2);
        res := stringAppendList({s1," = ",s2});
      then
        res;
    case BackendDAE.SOLVED_EQUATION(componentRef = cr, exp = e2)
      algorithm
        s1 := System.stringReplace(crefModelicaStr(cr, 0), "$", "");
        s2 := expModelicaStr(e2);
        res := stringAppendList({s1," = ",s2});
      then
        res;
    case BackendDAE.WHEN_EQUATION(whenEquation = weqn)
      algorithm
        res := BackendDump.whenEquationString(weqn, true);
      then
        res;
    case BackendDAE.RESIDUAL_EQUATION(exp = e)
      algorithm
        s1 := expModelicaStr(e);
        res := stringAppendList({s1, "= 0"});
      then
        res;
    case BackendDAE.ALGORITHM(alg = alg, source = source)
      algorithm
        res := DAEDump.dumpAlgorithmsStr({DAE.ALGORITHM(alg, source)});
      then
        res;
    case BackendDAE.IF_EQUATION(conditions=e1::expl, eqnstrue=eqns::eqnstrue, eqnsfalse=eqnsfalse)
      algorithm
        s1 := expModelicaStr(e1);
        s2 := stringDelimitList(List.map(eqns, dumpEquationString),"\n  ");
        s3 := stringAppendList({"if ",s1," then\n  ",s2});
        res := BackendDump.ifequationString(expl, eqnstrue, eqnsfalse, s3);
      then
        res;
    case BackendDAE.FOR_EQUATION(iter = iter, start = start, stop = stop, body = eqn)
      algorithm
        s1 := expModelicaStr(iter) + " in " + expModelicaStr(start) + " : " + expModelicaStr(stop);
        s2 := dumpEquationString(eqn);
        res := stringAppendList({"for ", s1, " loop\n    ", s2, "; end for; "});
      then
        res;
  end match;
end dumpEquationString;

annotation(__OpenModelica_Interface="backend_pipeline");
end DataReconciliation;

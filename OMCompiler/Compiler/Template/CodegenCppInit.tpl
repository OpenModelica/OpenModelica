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

package CodegenCppInit

import interface SimCodeTV;
import interface SimCodeBackendTV;
import CodegenUtil.*;
import CodegenCppCommon;

template modelInitXMLFile(SimCode simCode, String numRealVars, String numIntVars, String numBoolVars, String numStringVars, String FMUVersion, String FMUType, String FMUGuid, Boolean generateFMUModelDescription, String generatorComments, Text& complexStartExpressions, Text stateDerVectorName)
 "Generate a xml file that contains informations for initialization or for the FMU-structure"
::=
  match simCode
    case SIMCODE(modelInfo = MODELINFO(__)) then
      let variables = modelVariablesXML(simCode, modelInfo, varToArrayIndexMapping, '<%numRealVars%> - 1', '<%numIntVars%> - 1', '<%numBoolVars%> - 1', '<%numStringVars%> - 1', generateFMUModelDescription, complexStartExpressions, stateDerVectorName)
      //let algLoops = (listAppend(allEquations,initialEquations) |> eq => algLoopXML(eq, simCode, varToArrayIndexMapping, '<%numRealVars%> - 1') ;separator="\n")
      //let jacobianMatrices = jacobianMatricesXML(simCode.jacobianMatrices)
      let descriptionTag = if generateFMUModelDescription then "fmiModelDescription" else "ModelDescription"
      let fmiDescriptionAttributes = if generateFMUModelDescription then fmiDescriptionAttributes(simCode, FMUVersion, FMUType, FMUGuid) else 'modelName="<%dotPath(modelInfo.name)%>" generationTool="OpenModelica Compiler <%getVersionNr()%>"'
      let fmiTypeDefinitions = if generateFMUModelDescription then FMUExport.typeDefinitions(simCode)
      let fmiDefaultExperiment = if generateFMUModelDescription then fmuDefaultExperiment(simulationSettingsOpt) else defaultExperiment(simulationSettingsOpt)
      <<
      <?xml version="1.0" encoding="UTF-8"?>
      <!--Generated with the modifications: <%generatorComments%> -->
      <!--Take care about array indices, they are stored in column major layout.-->
      <<%descriptionTag%> <%fmiDescriptionAttributes%>>
        <%fmiTypeDefinitions%>
        <%fmiDefaultExperiment%>
        <ModelVariables>
          <%variables%>
        </ModelVariables>
      </<%descriptionTag%>>
      >>
      /*
        <%if boolNot(generateFMUModelDescription) then
        <<
        <AlgLoops>
          <%algLoops%>
        </AlgLoops>
        <Jacobian>
          <%jacobianMatrices%>
        </Jacobian>
        >>
        %>
      */
end modelInitXMLFile;

template defaultExperiment(Option<SimulationSettings> simulationSettingsOpt)
::=
  match simulationSettingsOpt
    case SOME(s as SIMULATION_SETTINGS(__)) then
      '<DefaultExperiment startTime="<%s.startTime%>" stopTime="<%s.stopTime%>" stepSize="<%s.stepSize%>" tolerance="<%s.tolerance%>" solver="<%Util.escapeModelicaStringToXmlString(s.method)%>" outputFormat="<%Util.escapeModelicaStringToXmlString(s.outputFormat)%>" variableFilter="<%Util.escapeModelicaStringToXmlString(s.variableFilter)%>"/>'
end defaultExperiment;

template fmuDefaultExperiment(Option<SimulationSettings> simulationSettingsOpt)
::=
  match simulationSettingsOpt
    case SOME(s as SIMULATION_SETTINGS(__)) then
      '<DefaultExperiment startTime="<%s.startTime%>" stopTime="<%s.stopTime%>" tolerance="<%s.tolerance%>" stepSize="<%s.stepSize%>"/>'
end fmuDefaultExperiment;

template fmiDescriptionAttributes(SimCode simCode, String FMUVersion, String FMUType, String FMUGuid)
::=
  if isFMIVersion20(FMUVersion) then FMUExport.modelDescriptionAttributes(simCode,FMUGuid)
  else fmiModelDescriptionAttributes(simCode,FMUGuid)
end fmiDescriptionAttributes;

template fmiModelDescriptionAttributes(SimCode simCode, String guid)
 "Generates code for ModelDescription file for FMU target."
::=
  match simCode
    case SIMCODE(modelInfo = MODELINFO(varInfo = vi as VARINFO(__), vars = SIMVARS(stateVars = listStates))) then
      let fmiVersion = '1.0'
      let modelName = System.stringReplace(dotPath(modelInfo.name),"$", "_D_")
      let modelIdentifier = System.stringReplace(fileNamePrefix,".", "_")
      let description = ''
      let author = ''
      let version= ''
      let generationTool= 'OpenModelica Compiler <%getVersionNr()%>'
      let generationDateAndTime = xsdateTime(Util.getCurrentDateTime())
      let variableNamingConvention = 'structured'
      let numberOfContinuousStates = vi.numStateVars
      let numberOfEventIndicators = FMUExport.numberOfEventIndicators(simCode)
      <<
      fmiVersion="<%fmiVersion%>"
      modelName="<%modelName%>"
      modelIdentifier="<%modelIdentifier%>"
      guid="{<%guid%>}"
      generationTool="<%generationTool%>"
      generationDateAndTime="<%generationDateAndTime%>"
      variableNamingConvention="<%variableNamingConvention%>"
      numberOfContinuousStates="<%numberOfContinuousStates%>"
      numberOfEventIndicators="<%numberOfEventIndicators%>"
      >>
end fmiModelDescriptionAttributes;

template xsdateTime(DateTime dt)
 "YYYY-MM-DDThh:mm:ssZ"
::=
  match dt
  case DATETIME(__) then '<%year%>-<%twodigit(mon)%>-<%twodigit(mday)%>T<%twodigit(hour)%>:<%twodigit(min)%>:<%twodigit(sec)%>Z'
end xsdateTime;

template modelVariablesXML(SimCode simCode, ModelInfo modelInfo, HashTableCrIListArray.HashTable varToArrayIndexMapping, String indexForUndefinedReferencesReal,
                           String indexForUndefinedReferencesInt, String indexForUndefinedReferencesBool, String indexForUndefinedReferencesString,
                           Boolean generateFMUModelDescription, Text& complexStartExpressions, Text stateDerVectorName)
 "Generates the xml code for the variable defintions."
::=
  match modelInfo
    case MODELINFO(vars=SIMVARS(__),varInfo=VARINFO(numAlgVars= numAlgVars, numDiscreteReal = numDiscreteReal, numOptimizeConstraints = numOptimizeConstraints)) then
      <<
      <%vars.stateVars       |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.derivativeVars  |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.algVars         |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.discreteAlgVars |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%/*vars.realOptimizeConstraintsVars
                             |> var hasindex i0 => scalarVariableXML(simCode, var,varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty*/%>
      <%/*vars.realOptimizeFinalConstraintsVars
                             |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty*/%>
      <%vars.paramVars       |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.aliasVars       |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesReal, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>

      <%vars.intAlgVars      |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesInt, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.intParamVars    |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesInt, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.intAliasVars    |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesInt, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>

      <%vars.boolAlgVars     |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesBool, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.boolParamVars   |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesBool, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.boolAliasVars   |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesBool, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>

      <%vars.stringAlgVars   |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesString, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.stringParamVars |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesString, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      <%vars.stringAliasVars |> var => scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferencesString, generateFMUModelDescription, complexStartExpressions, stateDerVectorName) ;separator="\n";empty%>
      >>
end modelVariablesXML;

template scalarVariableXML(SimCode simCode, SimVar simVar, HashTableCrIListArray.HashTable varToArrayIndexMapping, String indexForUndefinedReferences, Boolean generateFMUModelDescription, Text& complexStartExpressions, Text stateDerVectorName)
 "Generates code for ScalarVariable file for FMU target."
::=
  match simVar
    case SIMVAR(type_ = T_ARRAY(), arrayCref = SOME(__)) then
      let variableCode = if generateFMUModelDescription then fmuScalarVariableType(simVar) else
                                                             ScalarVariableType(simCode, name, aliasvar, unit, displayUnit, minValue, maxValue, initialValue, nominalValue, isFixed, type_, complexStartExpressions, stateDerVectorName)
      <<
      <ArrayVariable <%scalarVariableAttributeXML(simVar, simCode, indexForUndefinedReferences, generateFMUModelDescription)%>>
        <%variableCode%>
        <%simVar.numArrayElement |> dim => '<Dimension start="<%dim%>"/>'; separator="\n"%>
      </ArrayVariable>
      >>
    case SIMVAR(type_ = T_ARRAY()) then
      /* call ScalarVariableType for array to update complexStartExpressions */
      let _ = if not generateFMUModelDescription then
        ScalarVariableType(simCode, name, aliasvar, unit, displayUnit, minValue, maxValue, initialValue, nominalValue, isFixed, Types.arrayElementType(type_), complexStartExpressions, stateDerVectorName)
      /* roll out array as XML file only supports scalars */
      let &complexStartExpressionsForScalarsUnused = buffer ""
      '<%getScalarElements(simVar) |> var =>
        scalarVariableXML(simCode, var, varToArrayIndexMapping, indexForUndefinedReferences, generateFMUModelDescription, complexStartExpressionsForScalarsUnused, stateDerVectorName)
        ;separator="\n"%>'
    case SIMVAR(__) then
      let variableCode = if generateFMUModelDescription then fmuScalarVariableType(simVar) else
                                                             ScalarVariableType(simCode, name, aliasvar, unit, displayUnit, minValue, maxValue, initialValue, nominalValue, isFixed, type_, complexStartExpressions, stateDerVectorName)
      <<
      <ScalarVariable <%scalarVariableAttributeXML(simVar, simCode, indexForUndefinedReferences, generateFMUModelDescription)%>>
        <%variableCode%>
      </ScalarVariable>
      >>
end scalarVariableXML;

template fmuScalarVariableType(SimVar simvar)
::=
match simvar
case SIMVAR(__) then
  match type_
    case T_INTEGER(__) then '<Integer<%fmuStartString(simvar)%>/>'
    case T_REAL(__) then '<Real<%fmuStartString(simvar)%>/>'
    case T_BOOL(__) then '<Boolean<%fmuStartString(simvar)%>/>'
    case T_STRING(__) then '<String<%fmuStartString(simvar)%>/>'
    case T_ENUMERATION(__) then '<Enumeration declaredType="<%AbsynUtil.pathString(path, ".", false, false)%>"<%fmuStartString(simvar)%>/>'
    else 'UNKOWN_TYPE'
end fmuScalarVariableType;

template fmuStartString(SimVar simvar)
::=
match simvar
case SIMVAR(initialValue = initialValue, causality = causality, type_ = type_) then
  match initialValue
    case SOME(e as ICONST(__)) then ' start="<%initValXml(e, "")%>"'
    case SOME(e as RCONST(__)) then ' start="<%initValXml(e, "")%>"'
    case SOME(e as SCONST(__)) then ' start="<%initValXml(e, "")%>"'
    case SOME(e as BCONST(__)) then ' start="<%initValXml(e, "")%>"'
    case SOME(e as ENUM_LITERAL(__)) then ' start="<%initValXml(e, "")%>"'
    else
      match causality
        case SOME(INPUT(__)) then ' start="<%initDefaultValXml(type_)%>"'
        else ''
end fmuStartString;

template fmuCausality(Option<Causality> c)
::=
match c
  case SOME(NONECAUS(__)) then "none"
  case SOME(OUTPUT(__)) then "output"
  case SOME(INPUT(__)) then "input"
  else "internal"
end fmuCausality;

template scalarVariableAttributeXML(SimVar simVar, SimCode simCode, String indexForUndefinedReferences, Boolean generateFMUModelDescription)
 "Generates code for ScalarVariable Attribute file for FMU target."
::=
  match simVar
    case SIMVAR(source = SOURCE(info = info)) then
      let valueReference = SimCodeCodegenUtil.getValueReference(simVar, simCode, true)
      let alias = getAliasAttribute(aliasvar)
      let causalityAtt = if generateFMUModelDescription then fmuCausality(causality) else initCausality(causality)
      let variability = getVariablity(varKind)
      let description = if comment then 'description="<%Util.escapeModelicaStringToXmlString(comment)%>"'
      let hr = match hideResult case SOME(bval) then '<%bval%>'
      let aliasVariable = match aliasvar
        case ALIAS(varName = n)
        case NEGATEDALIAS(varName = n) then ' aliasVariable="<%System.stringReplace(Util.escapeModelicaStringToXmlString(crefStrNoUnderscore(n)),"$", "_D_")%>"'
      let additionalAttributes = if generateFMUModelDescription then '' else 'isProtected="<%isProtected%>" hideResult="<%hr%>" isDiscrete="<%isDiscrete%>" isValueChangeable="<%isValueChangeable%>"<%aliasVariable%>'
      <<
      name="<%System.stringReplace(Util.escapeModelicaStringToXmlString(crefStrNoUnderscore(name)),"$", "_D_")%>" valueReference="<%valueReference%>" <%description%> variability="<%variability%>" causality="<%causalityAtt%>" alias="<%alias%>" <%additionalAttributes%>
      >>
end scalarVariableAttributeXML;

template initCausality(Option<Causality> c)
 "The causality as in <prefix>_init.bin."
::=
match c
  case SOME(NONECAUS(__)) then "none"
  case SOME(OUTPUT(__)) then "output"
  case SOME(INPUT(__)) then "input"
  case SOME(PARAMETER(__)) then "parameter"
  case SOME(CALCULATED_PARAMETER(__)) then "calculatedParameter"
  else "local"
end initCausality;

template getAliasAttribute(AliasVariable aliasvar)
  "Returns the alias Attribute of ScalarVariable."
  ::=
  match aliasvar
    case NOALIAS(__) then "noAlias"
    case ALIAS(__) then "alias"
    case NEGATEDALIAS(__) then "negatedAlias"
    else "undefinedAliasType"
end getAliasAttribute;

template ScalarVariableType(SimCode simCode, DAE.ComponentRef simVarCref, AliasVariable simVarAlias, String unit, String displayUnit, Option<DAE.Exp> minValue, Option<DAE.Exp> maxValue, Option<DAE.Exp> startValue, Option<DAE.Exp> nominalValue, Boolean isFixed, DAE.Type type_, Text& complexStartExpressions, Text stateDerVectorName)
 "Generates code for ScalarVariable Type file for FMU target."
::=
  match Types.arrayElementType(type_)
    case T_INTEGER(__) then
      let start_  = ScalarVariableTypeStartAttribute(simCode, simVarCref, simVarAlias, startValue, "Int", complexStartExpressions, stateDerVectorName)
      let fixed_  = ' fixed="<%isFixed%>"'
      let min_    = attributeOptionString(minValue, "min")
      let max_    = attributeOptionString(maxValue, "max")
      let unit_   = unitString(unit, "unit")
      let disp_   = unitString(displayUnit, "displayUnit")
      '<Integer <%start_%><%fixed_%><%min_%><%max_%><%unit_%><%disp_%> />'
    case T_REAL(__) then
      let start_  = ScalarVariableTypeStartAttribute(simCode, simVarCref, simVarAlias, startValue, "Real", complexStartExpressions, stateDerVectorName)
      let fixed_  = ' fixed="<%isFixed%>"'
      let nom_    = ' useNominal="<%isSome(nominalValue)%>"<%attributeOptionString(nominalValue, "nominal")%>'
      let min_    = attributeOptionString(minValue, "min")
      let max_    = attributeOptionString(maxValue, "max")
      let unit_   = unitString(unit, "unit")
      let disp_   = unitString(displayUnit, "displayUnit")
      '<Real <%start_%><%fixed_%><%nom_%><%min_%><%max_%><%unit_%><%disp_%> />'
    case T_BOOL(__) then
      let start_  = ScalarVariableTypeStartAttribute(simCode, simVarCref, simVarAlias, startValue, "Bool", complexStartExpressions, stateDerVectorName)
      let fixed_  = ' fixed="<%isFixed%>"'
      let unit_   = unitString(unit, "unit")
      let disp_   = unitString(displayUnit, "displayUnit")
      '<Boolean <%start_%><%fixed_%><%unit_%><%disp_%> />'
    case T_STRING(__) then
      let start_  = ScalarVariableTypeStartAttribute(simCode, simVarCref, simVarAlias, startValue, "String", complexStartExpressions, stateDerVectorName)
      let fixed_  = ' fixed="<%isFixed%>"'
      let unit_   = unitString(unit, "unit")
      let disp_   = unitString(displayUnit, "displayUnit")
      '<String <%start_%><%fixed_%><%unit_%><%disp_%> />'
    case T_ENUMERATION(__) then
      let start_  = ScalarVariableTypeStartAttribute(simCode, simVarCref, simVarAlias, startValue, "Int", complexStartExpressions, stateDerVectorName)
      let fixed_  = ' fixed="<%isFixed%>"'
      let unit_   = unitString(unit, "unit")
      let disp_   = unitString(displayUnit, "displayUnit")
      '<Integer <%start_%><%fixed_%><%unit_%><%disp_%> />'
    case T_COMPLEX(complexClassType = ci as ClassInf.EXTERNAL_OBJ(__)) then
      '<ExternalObject path="<%escapeModelicaStringToXmlString(dotPath(ci.path))%>" />'
    else error(sourceInfo(), 'ScalarVariableType: <%unparseType(type_)%>')
end ScalarVariableType;

template attributeString(DAE.Exp exp, String attr_name)
::=
  match exp
    case ICONST(__)
    case RCONST(__)
    case SCONST(__)
    case BCONST(__)
    case ENUM_LITERAL(__) then ' <%attr_name%>="<%initValXml(exp, '')%>"'
    case ARRAY(__)        then if Expression.isSimpleLiteralValue(exp, true) then ' <%attr_name%>="<%array |> elem => initValXml(elem, '&quot;') ;separator=" "%>"' else ''
    /* this is basically an each operator, just write one value and repeat it for the size when using it later */
    case REDUCTION()      then if Expression.isSimpleLiteralValue(expr, true) then '<%attributeString(expr, attr_name)%>' else ''
    else ''
end attributeString;

template attributeOptionString(Option<DAE.Exp> exp_opt, String attr_name)
 "generates code for an attribute"
::=
  match exp_opt
    case SOME(exp) then attributeString(exp, attr_name)
    else ''
end attributeOptionString;

template unitString(String unit, String attr_name)
 "generates code for unit attribute"
::=
  if unit then ' <%attr_name%>="<%Util.escapeModelicaStringToXmlString(unit)%>"'
end unitString;

template ScalarVariableTypeStartAttribute(SimCode simCode, DAE.ComponentRef simVarCref, AliasVariable simVarAlias, Option<DAE.Exp> startValue, Text type, Text& complexStartExpressions, Text stateDerVectorName)
 "generates code for start attribute,
  adds non-constant start values to complexStartExpressions"
::=
  match startValue
    case SOME(exp) then
      let startString = attributeString(exp, "start")
      match startString
        case "" then
          let unsued = match simVarAlias
            case NOALIAS(__) then
              let &complexPreExpression = buffer ""
              let &varDecls = buffer ""
              let &extraFuncs = buffer ""
              let &extraFuncsDecl = buffer ""
              let crefStr = CodegenCppCommon.cref1(simVarCref, simCode , &extraFuncs, &extraFuncsDecl, "", contextOther, varDecls, stateDerVectorName, false)
              let expression = CodegenCppCommon.daeExp(exp, contextOther, &complexPreExpression, &varDecls, simCode, &extraFuncs , &extraFuncsDecl, "", stateDerVectorName, false)
              let &complexStartExpressions += '<%varDecls%><%complexPreExpression%>SystemDefaultImplementation::set<%type%>StartValue(<%crefStr%>,<%expression%>);<%\n%>'
              ''
            else ''
          ''
        else
          '<%startString%>'
    case NONE() then ''
end ScalarVariableTypeStartAttribute;

annotation(__OpenModelica_Interface="codegen_cpp_common");
end CodegenCppInit;

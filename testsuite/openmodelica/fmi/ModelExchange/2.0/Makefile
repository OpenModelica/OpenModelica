TEST = ../../../../rtest -v

TESTFILES = \
DerivativeAliasInitial.mos \
DiscreteInputEvent.mos \
AliasUnits.mos \
EnumerationTest.mos \
ExportFMUCLI.mos \
FmuCompletedStep.mos \
FmuDefaultExperiment.mos \
FmuDomainError.mos \
FmuNanGuess.mos \
FmuContainerDigestMismatch.mos \
FmuContainerReferenceInvalid.mos \
FmuFileNamePrefixDash.mos \
Fmi2ImportIndependent.mos \
Fmi2NoVariables.mos \
FmuOutputs.mos \
FmuSparseSolvers.mos \
FmuLibraryDependency.mos \
FmuLinkLibraries.mos \
FmuUserCFlags.mos \
FmuUserTab.mos \
HigherDerivativeNames.mos \
FmuStringInputs.mos \
FmuEventIndicators.mos \
FmuValueAccess.mos \
fmi2_builddescription.mos \
fmi2_import_initial_event.mos \
SamePlatform.mos \
ParallelInstances.mos \
StateDerivativeAliases.mos \
StringParameters.mos \
StructuredNames.mos \
derivativeUnits.mos \
fmi_attributes_01.mos \
fmi_attributes_02.mos \
fmi_attributes_03.mos \
fmi_attributes_04.mos \
fmi_attributes_05.mos \
fmi_attributes_06.mos \
fmi_attributes_07.mos \
fmi_attributes_08.mos \
fmi_attributes_09.mos \
fmi_attributes_10.mos \
fmi_attributes_11.mos \
fmi_attributes_12.mos \
fmi_attributes_13.mos \
fmi_attributes_14.mos \
fmi_attributes_15.mos \
fmi_attributes_16.mos \
fmi_attributes_17.mos \
fmi_attributes_18.mos \
fmi_attributes_19.mos \
fmi_attributes_20.mos \
fmi_attributes_21.mos \
fmi_attributes_22.mos \
fmi_attributes_23.mos \
fmi_attributes_24.mos \
fmi_attributes_25.mos \
fmi_attributes_26.mos \
fmi_directional_derivatives_clocked.mos \
fmi_directional_derivatives_init.mos \
fmi2_array_attributes_nb.mos \
fmi2_array_attributes.mos \
Issue13905.mos \
Issue13905_pool_expand.mos \
Issue16354.mos \
fmi_import_boolean.mos \
fmi_import_enum_names.mos \
fmi2_array_import.mos \
fmi2_array_nonscalarized.mos \
fmi2_assert_warning_instances.mos \
fmi2_arrays_initial_unknowns.mos \
fmi2_import_icon.mos \
fmi2_model_png.mos \
fmi2_terminals_and_icons.mos \
fmi2_fmustate_bounds.mos \
fmi2_fmustate_recover.mos \
fmi2_newdiscretestates_eventinfo.mos \
fmi2_newdiscretestates_reinit.mos \
fmi2_reset_heap.mos \
fmi2_string_variability.mos \
fmi_export_derivative_annotation.mos \
fmi_export_derivative_annotation_buildings.mos \
fmi_export_derivative_annotation_unused.mos \
fmiFilterTest.mos \
FMUResourceTest.mos \
NBTimeAlias.mos \
NBResources.mos \
HelloFMIWorld.mos \
HelloFMIWorldEvent.mos \
IntegerNetwork1.mos \
issue10978.mos \
Modelica_Mechanics_MultiBody_Examples_Elementary_DoublePendulum.mos \
Modelica_Mechanics_MultiBody_Examples_Elementary_Pendulum.mos \
Modelica.Electrical.Analog.Examples.ChuaCircuit.mos \
InitialUnknownsArrayParameter.mos \
ModelWithAlias.mos \
NominalPriority.mos \
QuotedIdentifierExport.mos \
RealFFT1.mos \
testAssert.mos \
testAssertEvent.mos \
testBug2764.mos \
testBug2765.mos \
testBug3034.mos \
testBug3049.mos \
testBug3763.mos \
testBug3846.mos \
testBug5673.mos \
testChangeParam.mos \
testClockedJacobian.mos \
testDgesvSources.mos \
testDisableDep.mos \
testDiscreteStructe.mos \
testInitialEquationsFMI.mos \
testModelicaStandardTables.mos \
TestSourceCodeFMU.mos \
TestSourceCodeFMUImporter.mos \
ticket5670.mos \
ticket6262.mos \
ZeroStates.mos \

# test that currently fail. Move up when fixed.
# Run make testfailing
FAILINGTESTFILES= \
testExperimentalFMU.mos \

FAILING_FMI_IMPORT = \
BooleanNetwork1.mos \
BouncingBall.mos \

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
FmuLibraryDependency-lib.c \
*.py \
FMUResourceTest \
Makefile \

CLEAN = `ls | grep -w -v -f deps.tmp`

.PHONY : test clean getdeps

test:
	@echo
	@echo Running tests...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) $(TESTFILES)

baseline:
	@echo
	@echo Updating badelines...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) -b $(TESTFILES)

# Cleans all files that are not listed as dependencies
clean :
	@echo $(DEPENDENCIES) | sed 's/ /\\|/g' > deps.tmp
	@rm -f $(CLEAN)

# Run this if you want to list out the files (dependencies).
# do it after cleaning and updating the folder
# then you can get a list of file names (which must be dependencies
# since you got them from repository + your own new files)
# then add them to the DEPENDENCIES. You can find the
# list in deps.txt
getdeps:
	@echo $(DEPENDENCIES) | sed 's/ /\\|/g' > deps.tmp
	@echo $(CLEAN) | sed -r 's/deps.txt|deps.tmp//g' | sed 's/ / \\\n/g' > deps.txt
	@echo Dependency list saved in deps.txt.
	@echo Copy the list from deps.txt and add it to the Makefile @DEPENDENCIES

failingtest :
	@echo
	@echo Running failing tests...
	@echo
	@$(TEST) -disabled $(FAILINGTESTFILES)

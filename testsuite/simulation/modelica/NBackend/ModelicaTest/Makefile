TEST = ../../../../rtest -v

TESTFILES = \
ModelicaTest.Tables.CombiTable2Ds.OneSidedDerivative2D.mos \
ModelicaTest.Blocks.Exponentiation.mos \
ModelicaTest.Fluid.TestComponents.Pipes.IdealMixing1.mos \
ModelicaTest.Fluid.TestComponents.Vessels.TestVolume.mos \
ModelicaTest.Media.TestOnly.WaterIF97_dewEnthalpy.mos \
ModelicaTest.Tables.CombiTable1Ds.Test1.mos \
ModelicaTest.Math.TestMatrices.mos \
ModelicaTest.Math.TestMatricesExamplesSolveLinearEquations.mos \
ModelicaTest.Media.TestAllProperties.ConstantPropertyLiquidWater.mos \
ModelicaTest.Blocks.IntegratorForceState.mos \
ModelicaTest.Blocks.StrictLimiters.mos \
ModelicaTest.Blocks.Continuous.mos \
ModelicaTest.Media.TestOnly.MoistAir.mos \
ModelicaTest.Media.TestOnly.MixIdealGasAir.mos \
ModelicaTest.Media.TestOnly.IdealGasN2Mix.mos \
ModelicaTest.Media.TestOnly.R134a_setState_phX.mos \
ModelicaTest.Media.TestAllProperties.IncompleteMedia.Essotherm650.mos \
ModelicaTest.Utilities.TestExamplesCalculator.mos \
ModelicaTest.Media.TestAllProperties.IncompleteMedia.ReferenceAir_dT.mos \
ModelicaTest.Fluid.TestComponents.Sensors.TestSpecificEnthalpy.mos \
ModelicaTest.Tables.CombiTimeTable.Test1.mos \
ModelicaTest.Utilities.TestInternal.mos \
ModelicaTest.Tables.CombiTable1Ds.Test3.mos \
ModelicaTest.MultiBody.Parts.Bodies.mos \
ModelicaTest.MultiBody.Joints.JointUPS.mos \
ModelicaTest.MultiBody.Forces.Spring2.mos \
ModelicaTest.Media.TestOnly.DryAirNasa.mos \
ModelicaTest.Tables.CombiTimeTable.Test35.mos \
ModelicaTest.Fluid.Dissipation.Verifications.HeatTransfer.HeatExchanger.kc_flatTube_KC.mos \

# test that currently fail. Move up when fixed.
# Run make failingtest
FAILINGTESTFILES = \

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
Makefile \

CLEAN = `ls | grep -w -v -f deps.tmp`

.PHONY : test clean getdeps failingtest

test:
	@echo
	@echo Running tests...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) $(TESTFILES)

# Cleans all files that are not listed as dependencies
clean:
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

failingtest:
	@echo
	@echo Running failing tests...
	@echo
	@$(TEST) -disabled $(FAILINGTESTFILES)

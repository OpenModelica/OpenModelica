TEST = ../../../rtest -v

TESTFILES = \
boolSubClocks.mos \
ClockedStateLoop.mos \
ClockedStatements.mos \
Bug3503.mos \
ClockInDeclaration.mos \
ClockedNonlinearSystem.mos \
ConstantMatrix.mos \
EventClock.mos \
EventClock_cpp.mos \
EventClockAndClassic.mos \
EventSubClock.mos \
InferredSampleClock.mos \
IfEquationPrevious.mos \
MutuallyDependentClocks.mos \
SampleConstant.mos \
ClockedDerWithoutSolver.mos \
SampleAtStateEvent.mos \
SamplingWithClocks.mos \
ShiftedSubClocks.mos \
SolverClockSubSample.mos \
subSample.mos \
SubClockExpressions.mos \
SynchronousFeatures.ControlledMassBasic.mos \
SynchronousFeatures.SpeedControl.mos \
SynchronousFeatures.ControlledMass.mos \
SynchronousFeatures.VaryingClock.mos \
VariableInterval.mos \
WhenClocks.mos \
Modelica_Synchronous.Examples.Elementary.BooleanSignals.TimeBasedStep.mos \
Modelica_Synchronous.Examples.Elementary.IntegerSignals.TimeBasedStep.mos \
Modelica_Synchronous.Examples.SimpleControlledDrive.ClockedWithDiscreteTextbookController.mos \
DID.mos \
TestClockParameterEvaluation.mos \
TickAtStateEvent.mos \
Ticket12245.mos


# test that currently fail. Move up when fixed.
# Run make failingtest
FAILINGTESTFILES = \
Modelica_Synchronous.Examples.Elementary.BooleanSignals.TimeBasedPulse.mos \
synch.mos \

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

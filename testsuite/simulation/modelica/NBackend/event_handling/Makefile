TEST = ../../../../rtest -v

TESTFILES = \
algorithmLocalBuffer.mos \
algorithmLoopInBranch.mos \
subscriptDependency.mos \
ifNoEventCondition.mos \
compositeEvent.mos \
algorithmWhenNoOutputs.mos \
whenIfStatements.mos \
whenIfBranches.mos \
spatialDistributionTuple.mos \
eventSystem.mos \
hybridSys.mos \
whenConditionAssertSplit.mos \
whenTimeEvents.mos \
algorithmWhen.mos\
algorithmWhenPreCondition.mos\
AssertNoEvent.mos\
integerIteratorNoEvent.mos\
algorithmWhenForLoop.mos\
mathEvents.mos\
mathEventsFor.mos\
relationSlotsFor.mos\
reinitStates.mos\
sampleFor.mos\
nestedIterators.mos\
compositeRelationEvents.mos\
inlineArgumentEvents.mos \
noEventReduction.mos\
infoJsonEquationOrder.mos\
discreteSampleCondition.mos\
algorithmWhenConditionOrder.mos\
algorithmWhenConditionLoop.mos \
whenForLoopEdge.mos\
whenBranchSplit.mos \
whenTupleGroups.mos \
whenArrayElements.mos\
forLoopSample.mos \
whenForAssert.mos \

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

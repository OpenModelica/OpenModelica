TEST = ../../../../rtest -v

TESTFILES = \
whenInitialPre.mos \
fixedStartParameterAlias.mos \
partialFixedArray.mos \
startCycleJacobian.mos \
recordParameterAlias.mos \
impureParameterBinding.mos \
functionParameterBinding.mos \
attributeInitParameter.mos \
whenAlgorithmArray.mos \
whenAlgorithmPre.mos \
whenAlgorithmPreCondition.mos \
whenAlgorithmRecord.mos \
algorithmOutputStart.mos \
algorithmRecordFieldSize.mos \
experimental_initialSimplified.mos \
initialSimplifiedBranchSizes.mos \
discreteCallArgument.mos \
functionOutputStart.mos \
whenTupleInit.mos \
unfixedParameterStart.mos \
functionOutputStartAlias.mos \
functionAliasStartLoop.mos \
functionAliasStartRecordArray.mos \
primaryParameterFor.mos \
primaryParameterRecord.mos \
resizableParameterBinding.mos \
primaryParameterRecordArray.mos \
homotopy_indirect.mos \
homotopy_no_loop.mos \
homotopyStartValue.mos \
init_alias_simplify.mos \
init_if_eq.mos \
init_if_exp.mos \
initialInEvent.mos \
initialNoReturnCall.mos \
TestInversePlant.mos \
initParamLinearSystem.mos \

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

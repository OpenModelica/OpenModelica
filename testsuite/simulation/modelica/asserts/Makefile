TEST = ../../../rtest -v

TESTFILES = \
AssertInIf.mos \
AssertInWhen.mos \
AssertOnce.mos \
AssertNoVariables.mos \
AssertTest.mos \
AssertTest1.mos \
AssertTest2.mos \
AssertTest3.mos \
AssertTest4.mos \
AssertTest5.mos \
AssertTest6.mos \
AssertTest7.mos \
ParameterMinMaxOrder.mos \
AssertTest8.mos \
AssertFunction.mos \
AssertEqualityConstraint.mos \
AssertSolverFailure.mos \
AssertStopsCvode.mos \
AssertValues.mos \
WarnRollback.mos \
testAssertSolve.mos \
TestAssert.mos \
powAssert1.mos \
powAssert2.mos \
powAssert3.mos \
powOddRoot.mos \

# test that currently fail. Move up when fixed.
# Run make testfailing
FAILINGTESTFILES=  \

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
Makefile



CLEAN = `ls | grep -w -v -f deps.tmp`

.PHONY : test clean getdeps

test:
	@echo
	@echo Running tests...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) $(TESTFILES)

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

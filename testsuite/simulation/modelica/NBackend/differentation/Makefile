TEST = ../../../../rtest -v

TESTFILES = \
adjoint_jacobian1.mos \
adjoint_jacobian2.mos \
adjoint_jacobian3.mos \
adjoint_jacobian4.mos \
adjoint_jacobian4_evaluation.mos \
adjoint_jacobian5.mos \
symbolicJacobianEvaluation.mos \
allTheBuildins.mos \
atan2Derivative.mos \
diff_subs.mos \
arrayDiff.mos \
powerArrayJacobian.mos \
arrayScalar.mos \
algebraicLoop.mos \
AlgLinearSystem.mos \
ArrayLinearSystem.mos \
numericJacobianRows.mos \
tornNLSJacobianRows.mos \
tornAdjointJacobian.mos \
symbolicJacobianEntries.mos \
derSeedJacobian.mos \
tupleAssignmentDerivative.mos \
noDerivative.mos \
noDerivativeJacobian.mos \
constantArgumentDerivative.mos \
functionInputDerivative.mos \
iteratorElementDerivative.mos \
recordArgumentDerivative.mos \
loopJacobianIterators.mos \
integerEnumDerivative.mos \
higherFunctionDerivative.mos \
zeroRecordCallDerivative.mos \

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

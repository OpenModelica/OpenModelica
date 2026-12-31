TEST = ../../../rtest -v

TESTFILES = \
	WhenElseWhenNoOutputs.mos \
17035.mos \
AlgorithmCondAssign1.mos \
AlgorithmCondAssign2.mos \
AlgorithmForInClass.mos \
AlgorithmForSubscript.mos \
ArrayConstructorDerivative.mos \
algorithms.mos \
AlgorithmSection.mos \
AlgorithmSize.mos \
AlgorithmTupleAssign.mos \
ArrayInitSorting.mos \
ArrayOutputsInLoop.mos \
ASubIfExp.mos \
bug_2452.mos \
bug_2271.mos \
bug_2286.mos \
bug_2286_literal.mos \
bug2888.mos \
bug_5659.mos \
bug_6068.mos \
bug_17335.mos \
CallInReduction.mos \
ComplexSystem.mos \
DoubleWhenSequential.mos \
ForIterator1.mos \
ForIterator2.mos \
ForIterator3.mos \
FuncDer.mos  \
FunctionDerivativeOuterProduct.mos \
FunctionDerivativeStatementOrder.mos \
FunctionalInputShortClass.mos \
FunctionalInputs.mos \
FunctionalInputOutputs.mos \
FunctionalInputDefault.mos \
FunctionalInputPartial.mos \
FunctionDerivativeLocalBinding.mos \
FunctionDerivativeZeroInput.mos \
FunctionOutputBindingOrder.mos \
FunctionIndirectRecursion.mos \
FunctionIndirectRecursion2.mos \
FunctionIndirectRecursion3.mos \
FunctionalInputInline.mos \
FunctionInReinit.mos \
FunctionInverseSolve.mos \
FunctionPointer.mos \
FunctionPointerArray.mos \
FunctionPointerArrayOutput.mos \
FunctionPointerRecordOutput.mos \
FunctionalDefaultArgument.mos \
FunctionTupleRecord.mos \
IntegralNewtonCotes.mos \
Interpolation.mos \
InverseAlgorithm1.mos \
InverseAlgorithm2.mos \
InverseAlgorithm3.mos \
InverseAlgorithm4.mos \
InverseAlgorithm5.mos \
Issue16192.mos \
Issue16198.mos \
LiteralLocalAlias.mos \
LocalVariableInit.mos \
MinMaxReductionLoop.mos \
ModelicaTest.Fluid.Dissipation.Verifications.HeatTransfer.Channel.kc_evenGapLaminar.mos \
NonexistentFunctionDerivative.mos \
SimplePeriodicSampler.mos \
QuotedFunctionArgument.mos \
SumSeriesWhile.mos \
TestCrossFunction.mos \
ticket-3477.mos \
TupleAssignCast.mos \
TupleReturn.mos \
val.mos \
whenDiscreteForLoop.mos \
whenFunctionTuple.mos \
WhenPriority.mos \
WhenStatement1.mos \
WhenStatement2.mos \
AlgorithmOutputsInArray.mos \
WhenStatement3.mos \
whenstatements.mos \
WhileEvents.mos \
AlgorithmArrayAlias.mos \
SumDerivative.mos \
IntegerArrayScalar.mos \
ZeroCross.mos \

# test that currently fail. Move up when fixed.
# Run make testfailing
FAILINGTESTFILES = \

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
Makefile \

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

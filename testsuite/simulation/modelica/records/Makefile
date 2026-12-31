TEST = ../../../rtest -v

TESTFILES = \
ATotal.mos \
ImplicitRecordEquation.mos \
constVar1.mos \
FunctionRecordModifiers.mos \
ConstantInRecordArray.mos \
constVar2.mos \
constVar4.mos \
InOutRecord.mos \
QuotedRecordMembers.mos \
InputRecord.mos \
RecordArrayMemory.mos \
RecordArrayOutputs.mos \
RecordArrayFields.mos \
RecordPartialFunction.mos \
RecordCoercion1.mos \
RecordConstantArray.mos \
RecordConstantInComponentArray.mos \
RecordConstructor1.mos \
RecordIfExpression.mos \
RecordNested1.mos \
RecordPre.mos \
RecordNestedFunction.mos \
RecordNestedModifier.mos \
RecordArrayFunction.mos \
RecordStructs.mos \
RecordArrayLoop.mos \
RecordTupleOutput.mos \
RecordResidual.mos \
RecordWhen1.mos \
RecordSelfAssignment.mos \
TestComplexSum1.mos \
RecordArrayInAlgorithm.mos \
TestComplexSum2.mos \
Ticket5134.mos \
Ticket12135.mos \
Ticket12135_inline.mos \
Ticket13009.mos \
Ticket14485.mos \
RecordOneMember.mos \
Ticket16177.mos \
Ticket16960.mos \
Ticket18769.mos \

# test that currently fail. Move up when fixed. 
# Run make testfailing
FAILINGTESTFILES=  \
constVar3.mos \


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

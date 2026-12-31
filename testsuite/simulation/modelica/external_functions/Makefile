TEST = ../../../rtest -v

TESTFILES = \
CevalModelicaStrings.mos \
ConstantExternalCall.mos \
EnvironmentVariable.mos \
ExternalCFuncInputOnly.mos \
ExternalInitOrder.mos \
ExternalFunctionsWasmJit.mos \
ExternalLibraries.mos \
ExternalNlsRecovery.mos \
ExternalProtectedArg.mos \
ExternalRecordStruct.mos \
ExternalRuntimeNames.mos \
ExternalRecordStructErrors.mos \
ExternalRecordStructMLS36.mos \
ExternalRHSFlag.mos \
ExternalStringArray.mos \
ExternalUncaughtException.mos \
extObj_ticket3446.mos \
ExtObj.mos \
ExtObjNotConstructed.mos \
ExtObjStringParam.mos \
GetExternalFunctions.mos \
ImplicitArray.mos \
LapackInverse.mos \
ProcessesMSVC.mos \
LibraryMSVC.mos \
Matrix.mos \
MDD_test.mos \
ModelicaIOMatrix.mos \
ModelicaIOMatrix73.mos \
ModelicaIOMatrixAppend.mos \
ModelicaUtilities.mos \
PrebuiltWasmExternals.mos \
QualifiedCrefArg.mos \
RecordMemberArguments.mos \
TestRoots.mos \
ts.mos \
UserDllCompilerDirectory.mos \
UserDllModelicaError.mos

# test that currently fail. Move up when fixed.
# Run make testfailing
FAILINGTESTFILES=  \
InitialConstantSection.mos



# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
Makefile \
ExternalCFuncInputOnly.c \
ExternalCFuncInputOnly.h \
ExternalFunc1_ext.h \
ExternalFunc1.c \
ExternalFunc2.c \
ExternalFunc2.h \
ExternalNlsRecovery-f.c \
ExternalRecordStruct.c \
ExternalRuntimeNames-f.c \
ExternalRecordStructMLS36.c \
ExternalRHSFlag.c \
ExternalUncaughtException.c \
ExtObj.c \
ExtObj.h \
ExtObjNotConstructed.ext.c \
ExtObjOrder.h \
ExtObjStringParam.ext.c \
ExtObjStringParam.ext.h \
Func.c \
Func.h \
InOutStrings_fkn1.cc \
InOutStrings_fkn2.cc \
ModelicaUtilities.myExtFunction.c \
PrebuiltWasmExternals \
QualifiedCrefArg-f.c \
testTables.txt \
UserDllCompilerDirectory-lib.c \
UserDllModelicaError-lib.c \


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

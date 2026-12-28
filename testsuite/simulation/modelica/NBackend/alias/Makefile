TEST = ../../../../rtest -v

TESTFILES = \
fixedAlias.mos \
AliasArrayElementStart.mos \
ArrayAliasFunctionCall.mos \
booleanArrayNot.mos \
aliasAttributeLookup.mos \
AliasParameterFixedFalse.mos \
AliasIntegerNonTrivial.mos \
AliasBoundsNegated.mos \
AliasBoundsNegatedOneSided.mos \
AliasBoundsThree.mos \
AliasNominalPriority.mos \
ArrayAliasBoundsNegated.mos \
Alias.mos \
Alias2.mos \
Alias_test1.mos \
Alias_test_fixed_start_param.mos \
Alias_test3.mos \
Alias_test4.mos \
Alias_test5.mos \
ArrayAlias1.mos \
ArrayAlias2.mos \
ArrayAliasSizeOne.mos \
ForEquationAlias.mos \
LiteralArrayAlias.mos \
LiteralMatrixRowAlias.mos \
Alias_pre.mos \
AliasCyclic.mos \
AliasCyclic1.mos \
AliasCyclic2.mos \
AliasCyclic3.mos \
AliasCyclic4.mos \
AliasCyclic5.mos \
AliasCyclic6.mos \
AliasCyclic7.mos \
AliasCyclic8.mos \
AliasCyclicReal.mos \
AliasFollowUpWhen.mos \
AliasStartPriority.mos \
AliasArrayStartParameter.mos \
RecordFieldConstantAlias.mos \
AliasWhenInitial.mos \
AliasZeroProduct.mos \
AliasIntegerToReal.mos \

# test that currently fail. Move up when fixed.
# Run make failingtest
FAILINGTESTFILES = \
Alias3.mos \

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
Makefile \
ReferenceFiles \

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

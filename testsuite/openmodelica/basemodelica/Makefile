# BuiltinReal.mos fails when using Cevalfunc.mo! the values are OK, the display is different!
TEST = ../../rtest -v


ifeq ($(OMDEV),)
	PATH := ./:${PATH}
else
	# this DOES NOT WORK ON WINDOWS! PATH := ./;${PATH}
endif

TESTFILES = \
	ArrayBinding1.mo \
	Break1.mo \
	Comments.mo \
	DoublePendulum.mos \
	EmptyArray1.mo \
	Enum1.mo \
	EnumArraySubscript1.mo \
	Expression1.mo \
	FlowAlias1.mos \
	FlowAlias2.mos \
	FlowAlias3.mos \
	FlowAlias4.mos \
	FlowAlias5.mos \
	FlowAlias6.mos \
	FlowAlias7.mos \
	FlowAlias8.mos \
	FlowAlias9.mos \
	FlowAlias10.mos \
	FlowAlias11.mos \
	FlowAlias12.mos \
	FlowAlias13.mos \
	FlowAlias14.mos \
	FlowAliasFixedStart1.mos \
	FlowAliasFixedStart2.mos \
	Functional1.mo \
	If1.mo \
	If2.mo \
	Inline1.mo \
	Inline2.mo \
	Inline3.mo \
	Inline4.mo \
	Inline5.mo \
	Inline6.mo \
	InStreamNominalThreshold.mo \
	MoveBindings1.mo \
	NonScalarizedWithRecords1.mo \
	NonScalarizedWithoutRecords1.mo \
	PartiallyScalarizedWithRecords1.mo \
	PartiallyScalarizedWithoutRecords1.mo \
	Record1.mo \
	Record2.mo \
	Record3.mo \
	Record4.mo \
	Record5.mo \
	Record6.mo \
	Record7.mo \
	Record8.mo \
	Scalarize1.mo \
	Scalarize2.mo \
	Scalarize3.mo \
	Scalarize4.mo \
	Scalarize5.mo \
	Scalarize6.mo \
	Scalarize7.mo \
	Scalarize8.mo \
	ScalarizeFor1.mo \
	ScalarizedWithRecords1.mo \
	ScalarizedWithoutRecords1.mo \
	SD.mo \
	SimpleCoolingCycle.mo \
	StateSelect1.mo \
	String1.mo \
  Tables.mos \
	Tuple1.mo \
	Tuple2.mo \


# test that currently fail. Move up when fixed.
# Run make testfailing
FAILINGTESTFILES= \

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
Makefile


CLEAN = `ls | grep -w -v -f deps.tmp`

.PHONY : test clean getdeps failingtest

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

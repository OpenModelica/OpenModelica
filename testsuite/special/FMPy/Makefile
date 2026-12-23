OMC := $(shell test -e ../../../build/install_cmake/bin/omc && echo ../../../build/install_cmake/bin/omc \
               || test -e ../../../build_cmake/install_cmake/bin/omc && echo ../../../build_cmake/install_cmake/bin/omc \
               || echo ../../../build/bin/omc )
OMC := $(shell realpath $(OMC))

FMPY_CALL = python3 -m fmpy

SOURCE_FMUS = FmuExportCrossCompile \
              RoomHeating_OM_RH \
              WaterTank_Control \
              WaterTank_TestSingleWaterTank \
              BouncingBall \
              TableTest

# The FMUs with binaries of ../FmuExportCrossCompile
BINARY_FMUS = FmuExportCrossCompile \
              RoomHeating_OM_RH \
              WaterTank_Control \
              WaterTank_TestSingleWaterTank \
              BouncingBall \
              Pendulum \
              LeastSquares \
              ExternalDependency \
              ExternalDependencyCVode

.PHONY: all test fmus source-fmus clean

all: fmus
	$(MAKE) test

test: $(SOURCE_FMUS:%=test-source-%) $(BINARY_FMUS:%=test-binary-%)

test-source-%:
	$(FMPY_CALL) compile $*.fmu
	$(FMPY_CALL) simulate $*.fmu

test-binary-%:
	$(FMPY_CALL) simulate ../FmuExportCrossCompile/$*.fmu

fmus: source-fmus
	$(MAKE) -C ../FmuExportCrossCompile

source-fmus:
	HOME=$(CURDIR)/../../../libraries/ $(OMC) sourceFMUs.mos

clean:
	rm -rf *.fmu *.fmutmp *.json *.log *.libs *.makefile

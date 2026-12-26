.PHONY: clean test fmuExportCrossCompile ExternalDependency

# I hate if conditions in make...
OMC := $(shell test -e ../../../build/install_cmake/bin/omc && echo ../../../build/install_cmake/bin/omc \
               || test -e ../../../build_cmake/install_cmake/bin/omc && echo ../../../build_cmake/install_cmake/bin/omc \
               || echo ../../../build/bin/omc )
OMC := $(shell realpath $(OMC))

CROSS_FMUS = FmuExportCrossCompile RoomHeating_OM_RH WaterTank_Control WaterTank_TestSingleWaterTank \
             BouncingBall Pendulum LeastSquares
EXTERNAL_FMUS = ExternalDependency ExternalDependencyCVode

test: clean
	$(MAKE) fmuExportCrossCompile
	$(MAKE) ExternalDependency

fmuExportCrossCompile:
	HOME=$(CURDIR)/../../../libraries/ $(OMC) fmuExportCrossCompile.mos
	$(MAKE) $(CROSS_FMUS:%=check-%)
# FreeBSD binds a stat without a version to the one with the struct stat of FreeBSD 11.
	@readelf -W --dyn-syms BouncingBall.fmutmp/binaries/x86_64-freebsd/BouncingBall.so | grep -q ' stat@FBSD_1.5'
# LAPACK is in the FMU; macOS has it.
	$(call assert-binary,LeastSquares.fmutmp/binaries/linux64/libopenblas.so.0,ELF 64-bit .*shared object,x86-64)
	$(call assert-binary,LeastSquares.fmutmp/binaries/x86_64-freebsd/libopenblas.so.0,ELF 64-bit .*shared object,x86-64.*FreeBSD)
	$(call assert-binary,LeastSquares.fmutmp/binaries/win64/libopenblas.dll,PE32\+ .*\(DLL\),x86-64)
	@grep -q Accelerate.framework LeastSquares.fmutmp/binaries/darwin64/LeastSquares.dylib
	@grep -q Accelerate.framework LeastSquares.fmutmp/binaries/aarch64-darwin/LeastSquares.dylib

# Export a model depending on a pre-compiled external C library.
EXTLIB = ExtLib/Resources/Library
ADDONE = clang -c -O1 -IExtLib/Resources/Include ExtLib/Resources/C-Sources/addOne.c
LLD = $(dir $(OMC))../lib/x86_64-linux-gnu/omc/lld
LD_MACOS = $(LLD) -flavor darwin -dylib -platform_version macos 13.0 13.0 -undefined dynamic_lookup \
           -install_name /usr/local/lib/libaddOne.dylib

ExternalDependency:
	mkdir -p $(EXTLIB)/linux64 $(EXTLIB)/win64 $(EXTLIB)/darwin64 $(EXTLIB)/aarch64-darwin $(EXTLIB)/x86_64-freebsd
	$(ADDONE) -fPIC -o addOne.linux64.o
	$(LLD) -flavor gnu -shared -o $(EXTLIB)/linux64/libaddOne.so addOne.linux64.o
	$(ADDONE) -fPIC --target=x86_64-unknown-freebsd15 -o addOne.x86_64-freebsd.o
	$(LLD) -flavor gnu -shared -o $(EXTLIB)/x86_64-freebsd/libaddOne.so addOne.x86_64-freebsd.o
	$(ADDONE) --target=x86_64-w64-windows-gnu -o addOne.win64.o
	$(LLD) -flavor link /dll /noentry /nodefaultlib /noimplib /export:addOne /out:$(EXTLIB)/win64/addOne.dll addOne.win64.o
	$(ADDONE) --target=x86_64-apple-macos13 -o addOne.darwin64.o
	$(LD_MACOS) -arch x86_64 -o $(EXTLIB)/darwin64/libaddOne.dylib addOne.darwin64.o
	$(ADDONE) --target=arm64-apple-macos13 -o addOne.aarch64-darwin.o
	$(LD_MACOS) -arch arm64 -o $(EXTLIB)/aarch64-darwin/libaddOne.dylib addOne.aarch64-darwin.o
	HOME=$(CURDIR)/../../../libraries/ $(OMC) ExternalDependency.mos
	$(MAKE) $(EXTERNAL_FMUS:%=check-external-%)
	@grep -q cvode ExternalDependencyCVode.fmutmp/resources/ExternalDependencyCVode_flags.json || (cat ExternalDependencyCVode.fmutmp/resources/ExternalDependencyCVode_flags.json ; false)

# The wording of `file` changed between versions, e.g. file 5.41 prints
#   PE32 executable (DLL) (console) Intel 80386, for MS Windows
# while file 5.46 prints
#   PE32 executable for MS Windows 4.00 (DLL), Intel i386
# so only match the words identifying object format and architecture.
# Usage: $(call assert-binary,<file>,<format regex>,<architecture regex>)
assert-binary = @file $(1) | grep -E '$(2)' | grep -E '$(3)' > /dev/null || (file $(1) ; false)

# The external library has to be shipped inside the FMU, otherwise it can't be loaded
# on a machine that doesn't have the Modelica library installed.
check-external-%: check-%
	$(call assert-binary,$*.fmutmp/binaries/linux64/libaddOne.so,ELF 64-bit .*shared object,x86-64)
	$(call assert-binary,$*.fmutmp/binaries/x86_64-freebsd/libaddOne.so,ELF 64-bit .*shared object,x86-64.*FreeBSD)
	$(call assert-binary,$*.fmutmp/binaries/win64/addOne.dll,PE32\+ .*\(DLL\),x86-64)
	$(call assert-binary,$*.fmutmp/binaries/darwin64/libaddOne.dylib,Mach-O 64-bit .*shared library,x86_64)
	$(call assert-binary,$*.fmutmp/binaries/aarch64-darwin/libaddOne.dylib,Mach-O 64-bit .*shared library,arm64)
	@grep -q @rpath/libaddOne.dylib $*.fmutmp/binaries/darwin64/$*.dylib
	@grep -q @rpath/libaddOne.dylib $*.fmutmp/binaries/aarch64-darwin/$*.dylib

check-%: %.fmu
	unzip -q $< -d $*.fmutmp
	$(call assert-binary,$*.fmutmp/binaries/linux64/$*.so,ELF 64-bit .*shared object,x86-64)
	$(call assert-binary,$*.fmutmp/binaries/x86_64-freebsd/$*.so,ELF 64-bit .*shared object,x86-64.*FreeBSD)
	$(call assert-binary,$*.fmutmp/binaries/win64/$*.dll,PE32\+ .*\(DLL\),x86-64)
	$(call assert-binary,$*.fmutmp/binaries/darwin64/$*.dylib,Mach-O 64-bit .*shared library,x86_64)
	$(call assert-binary,$*.fmutmp/binaries/aarch64-darwin/$*.dylib,Mach-O 64-bit .*shared library,arm64)

clean:
	rm -rf *.fmu *.fmutmp *.json *.log *.o
	rm -rf ExtLib/Resources/Library/

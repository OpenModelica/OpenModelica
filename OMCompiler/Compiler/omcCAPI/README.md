# omcCAPI — libOMCDLL

`libOMCDLL` is a thin C API around `libOpenModelicaCompiler`. It lets an
external program drive the OpenModelica Compiler (omc) **in-process**  through a
small set of `extern "C"` functions:

```c
#include "OMC.h"

InitMetaOMC();
OMCData *omc = NULL;
InitOMC(&omc, "clang", openModelicaHome);
char *reply = NULL;
SendCommand(omc, "loadModel(Modelica)", &reply);
SendCommand(omc, "getVersion()", &reply);
FreeOMC(omc);
```

See [include/OMC.h](include/OMC.h) for the full API. Every call returns a status
flag (`> 0` ok, `<= 0` error); `GetError()` returns the message.

## Building

The Rust omc (`OM_OMC_ENABLE_RUST`) always builds it from the `omc_capi` crate
in `../OpenModelica.rs/omc_capi`. Each `OMCData` instance runs omc on a thread
of its own, and `InitOMC` does not use its `compiler` and `openModelicaHome`
arguments: omc finds its installation from the location of
`libOpenModelicaCompiler`.

The C omc builds [src/OMC.cpp](src/OMC.cpp) when `OM_OMC_BUILD_OMCDLL` is `ON`
(the default on MinGW Windows, opt-in elsewhere):

```
cmake -DOM_OMC_BUILD_OMCDLL=ON ...
```

It is installed as `libOMCDLL.dll` in `<prefix>/bin` on Windows and as
`libOMCDLL.{so,dylib}` next to `libOpenModelicaCompiler` elsewhere, plus `OMC.h`
/ `OMCAPI.h` under `<prefix>/include/omc`.

## Test

[test/verify_libOMCDLL.c](test/verify_libOMCDLL.c) loads the library at runtime
and exercises the API. It is registered as the CTest `omcCAPI-libOMCDLL-usable`
(runs with `ctest -R omcCAPI`, needs CMake >= 3.22) and can also be built and run
by hand — see [test/README.md](test/README.md).

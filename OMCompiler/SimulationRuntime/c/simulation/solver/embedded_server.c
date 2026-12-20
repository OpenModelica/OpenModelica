/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC), c/o Linköpings
 * universitet, Department of Computer and Information Science, SE-58183 Linköping, Sweden. All rights
 * reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF THE BSD NEW LICENSE OR THE
 * AGPL VERSION 3 LICENSE OR THE OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8. ANY
 * USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES RECIPIENT'S
 * ACCEPTANCE OF THE BSD NEW LICENSE OR THE OSMC PUBLIC LICENSE OR THE AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium) Public License
 * (OSMC-PL) are obtained from OSMC, either from the above address, from the URLs:
 * http://www.openmodelica.org or https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica, and in the OpenModelica distribution. GNU
 * AGPL version 3 is obtained from: https://www.gnu.org/licenses/licenses.html#GPL. The BSD NEW
 * License is obtained from: http://www.opensource.org/licenses/BSD-3-Clause.
 *
 * This program is distributed WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY
 * SET FORTH IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF
 * OSMC-PL.
 *
 */

#include "../../util/omc_init.h"
#include "embedded_server.h"

#if defined(__MINGW32__) || defined(_MSC_VER)
#include "util/omc_msvc.h"
#define UPC_DA
#define DLL_EXT ".dll"
#elif defined(__APPLE__)
#include <dlfcn.h>
#define DLL_EXT ".dylib"
#else
#include <dlfcn.h>
#define DLL_EXT ".so"
#endif

void* no_embedded_server_init(DATA *data, double tout, double step, const char *argv_0, void (*omc_real_time_sync_update)(DATA *data, double scaling), int port)
{
  return NULL;
}

void no_wait_for_step(void *handle)
{
}

void no_embedded_server_deinit(void *handle)
{
}

int no_embedded_server_update(void *handle, double tout, int *terminate)
{
  return 0;
}

void* (*embedded_server_init)(DATA *data, double tout, double step, const char *argv_0, void (*omc_real_time_sync_update)(DATA *data, double scaling), int port) = no_embedded_server_init;
void (*wait_for_step)(void*) = no_wait_for_step;
void (*embedded_server_deinit)(void*) = no_embedded_server_deinit;
// Tells the embedded server that a simulation step has passed; the server
// can read/write values from/to the simulator
int (*embedded_server_update)(void*, double tout, int*) = no_embedded_server_update;

void* embedded_server_load_functions(const char *server_name)
{
  void *dll, *funcInit, *funcWaitForStep, *funcDeinit, *funcUpdate;
  if (NULL==server_name || 0==strcmp("none", server_name)) {
    return NULL;
  }
  if (0==strcmp("opc-ua", server_name)) {
    server_name = "libomopcua" DLL_EXT;
  } else if (0==strcmp("opc-da", server_name)) {
#if defined(UPC_DA)
    server_name = "libomopcda" DLL_EXT;
#else
    errorStreamPrint(OMC_LOG_DEBUG, 0, "OPC DA interface is not available on this platform (requires WIN32)");
    omc_error_raise(omc_thread_data(NULL, NULL));
    return NULL;
#endif
  }
  infoStreamPrint(OMC_LOG_DEBUG, 0, "Try to load embedded server %s", server_name);
  dll = dlopen(server_name, RTLD_LAZY);

  if (dll == NULL) {
    errorStreamPrint(OMC_LOG_DEBUG, 0, "Failed to load shared object %s: %s\n", server_name, dlerror());
    omc_error_raise(omc_thread_data(NULL, NULL));
    return NULL;
  }

  funcInit = dlsym(dll, "omc_embedded_server_init");
  if (!funcInit) {
    errorStreamPrint(OMC_LOG_DEBUG, 0, "Failed to load function omc_embedded_server_init: %s\n", dlerror());
    omc_error_raise(omc_thread_data(NULL, NULL));
    return NULL;
  }
  funcWaitForStep = dlsym(dll, "omc_wait_for_step");
  if (!funcWaitForStep) {
    errorStreamPrint(OMC_LOG_DEBUG, 0, "Failed to load function omc_wait_for_step: %s\n", dlerror());
    omc_error_raise(omc_thread_data(NULL, NULL));
    return NULL;
  }
  funcDeinit = dlsym(dll, "omc_embedded_server_deinit");
  if (!funcDeinit) {
    errorStreamPrint(OMC_LOG_DEBUG, 0, "Failed to load function omc_embedded_server_deinit: %s\n", dlerror());
    omc_error_raise(omc_thread_data(NULL, NULL));
    return NULL;
  }
  funcUpdate = dlsym(dll, "omc_embedded_server_update");
  if (!funcUpdate) {
    errorStreamPrint(OMC_LOG_DEBUG, 0, "Failed to load function omc_embedded_server_update: %s\n", dlerror());
    omc_error_raise(omc_thread_data(NULL, NULL));
    return NULL;
  }

  // ISO C forbids assignment between function pointer and ‘void *’ [-Wpedantic]
  // dlsym with -pedantic is tricky, the following workaround is from the dlsym man page but still a hack
  *(void**)(&embedded_server_init) = funcInit;
  *(void**)(&wait_for_step) = funcWaitForStep;
  *(void**)(&embedded_server_deinit) = funcDeinit;
  *(void**)(&embedded_server_update) = funcUpdate;

  return dll;
}

void embedded_server_unload_functions(void *dllHandle)
{
  if (dllHandle) {
    dlclose(dllHandle);
  }
}

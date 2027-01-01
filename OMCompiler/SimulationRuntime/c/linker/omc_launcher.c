/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2027, Open Source Modelica Consortium (OSMC), c/o Linköpings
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

/* The executable of a model that omc links as a shared library: omc copies
 * it to <model>[.exe], and it runs omcDllMain of <model>.so, .dylib or .dll.
 */

#include <stdio.h>

typedef int (*omc_entry)(int, char **);

#if defined(_WIN32)

#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

int wmain(int argc, wchar_t **wargv)
{
  static wchar_t path[32768];
  DWORD n = GetModuleFileNameW(NULL, path, 32768 - 4);
  if (n == 0 || n >= 32768 - 4) {
    fputs("omc_launcher: cannot find the path of the executable\n", stderr);
    return 1;
  }
  if (n > 4 && _wcsicmp(path + n - 4, L".exe") == 0) {
    n -= 4;
  }
  memcpy(path + n, L".dll", sizeof L".dll");
  HMODULE lib = LoadLibraryExW(path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
  if (!lib) {
    fwprintf(stderr, L"%ls: cannot load the library (error %lu)\n", path, GetLastError());
    return 1;
  }
  omc_entry entry = (omc_entry)(void (*)(void))GetProcAddress(lib, "omcDllMain");
  if (!entry) {
    fwprintf(stderr, L"%ls: no omcDllMain\n", path);
    return 1;
  }
  char **argv = calloc(argc + 1, sizeof(char *));
  if (!argv) {
    return 1;
  }
  for (int i = 0; i < argc; i++) {
    int size = WideCharToMultiByte(CP_UTF8, 0, wargv[i], -1, NULL, 0, NULL, NULL);
    argv[i] = malloc(size);
    if (!argv[i]) {
      return 1;
    }
    WideCharToMultiByte(CP_UTF8, 0, wargv[i], -1, argv[i], size, NULL, NULL);
  }
  return entry(argc, argv);
}

#else

#include <dlfcn.h>
#include <limits.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

#if defined(__APPLE__)
#include <mach-o/dyld.h>
#define OMC_LIB_EXT ".dylib"
#else
#if defined(__FreeBSD__)
#include <sys/auxv.h>
#endif
#define OMC_LIB_EXT ".so"
#endif

int main(int argc, char **argv)
{
  char exe[PATH_MAX], path[PATH_MAX + sizeof OMC_LIB_EXT];
#if defined(__APPLE__)
  uint32_t size = sizeof exe;
  int found = _NSGetExecutablePath(exe, &size) == 0;
#elif defined(__FreeBSD__)
  int found = elf_aux_info(AT_EXECPATH, exe, sizeof exe) == 0;
#else
  ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
  int found = n > 0;
  if (found) {
    exe[n] = 0;
  }
#endif
  if (!found) {
    fputs("omc_launcher: cannot find the path of the executable\n", stderr);
    return 1;
  }
  snprintf(path, sizeof path, "%s%s", exe, OMC_LIB_EXT);
  void *lib = dlopen(path, RTLD_NOW | RTLD_GLOBAL);
  void *sym = lib ? dlsym(lib, "omcDllMain") : NULL;
  omc_entry entry;
  memcpy(&entry, &sym, sizeof entry);
  if (!entry) {
    fprintf(stderr, "%s\n", dlerror());
    return 1;
  }
  return entry(argc, argv);
}

#endif

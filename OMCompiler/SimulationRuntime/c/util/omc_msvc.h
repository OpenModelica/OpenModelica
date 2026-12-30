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
#ifndef __OPENMODELICA_MSVC_H
#define __OPENMODELICA_MSVC_H

#ifdef __cplusplus
extern "C" {
#endif

#include <math.h> /* Make sure we try to get INFINITY and NAN from the system. They are way cooler */
/*For _MAX_PATH on MSVC */
#include <stdlib.h>

#ifndef NaN
#define NaN NAN
#endif

union MSVC_FLOAT_HACK
{
   unsigned char Bytes[4];
   float Value;
};
#ifndef INFINITY
static union MSVC_FLOAT_HACK __INFINITY = {{0x00, 0x00, 0x80, 0x7F}};
#define INFINITY (__INFINITY.Value)
#endif

#ifndef NAN
static union MSVC_FLOAT_HACK __NAN = {{0x00, 0x00, 0xC0, 0x7F}};
#define NAN (__NAN.Value)
#endif

/* A static variable with a value for each thread */
#if defined(_MSC_VER)
#define OMC_THREAD_LOCAL __declspec(thread)
#else
#define OMC_THREAD_LOCAL __thread
#endif

/* for non GNU compilers (clang-cl supports __attribute__, so exclude it) */
#if !defined(__GNUC__) && !defined(__clang__)
#define __attribute__(x)
#endif

/* Compatibility header for MSVC compiler.
 * (Things that MinGW has but MSVC does not)
 */
#if defined(_MSC_VER)

#ifndef S_ISDIR
#define S_ISDIR(mode)  (((mode) & S_IFMT) == S_IFDIR)
#endif

#ifndef S_ISREG
#define S_ISREG(mode)  (((mode) & S_IFMT) == S_IFREG)
#endif

/* get rid of inline for MSVC */
#define OMC_INLINE

#ifndef WIN32
#define WIN32
#endif

#define geteuid(void) (-1)

#if _MSC_VER < 1800 /* VS 2013 */
#define round(dbl) ((dbl) < 0.0 ? ceil((dbl) - 0.5) : floor((dbl) + 0.5))
#define fmax(x, y) ((x>y)?x:y)
#define fmin(x, y) ((x<y)?x:y)
#define trunc(a) ((double)((int)(a)))
#endif

#define PATH_MAX _MAX_PATH
#include <stdarg.h>
char *realpath(const char *path, char *resolved_path);
int asprintf(char **strp, const char *fmt, ...);
int vasprintf(char **strp, const char *fmt, va_list ap);

unsigned int alarm (unsigned int seconds);

#include <float.h>
/* VS 2013 has isinf and isnan; in C++ they are functions that a macro breaks. */
#if !defined(isinf) && _MSC_VER < 1800
#define isinf(d) (!_finite(d) && !_isnan(d))
#endif
#if !defined(isnan) && _MSC_VER < 1800
#define isnan _isnan
#endif
#define fpu_error(x) (isinf(x) || isnan(x))


#if _MSC_VER < 1900 /* VS 2015 */
#define snprintf sprintf_s
#if !defined(snprintf)
#define snprintf snprintf_s
#endif
#endif

/* POSIX strtok_r is strtok_s on MSVC (identical signature). */
#define strtok_r strtok_s

#else /* not msvc */

/* define inline for non-MSVC */
#define OMC_INLINE inline

#endif /* end msvc */

#if defined(__MINGW32__)
#include <stdarg.h>
char *realpath(const char *path, char *resolved_path);
int asprintf(char **strp, const char *fmt, ...);
int vasprintf(char **strp, const char *fmt, va_list ap);
unsigned int alarm (unsigned int seconds);
#endif

#if (defined(__MINGW32__) || defined(_MSC_VER)) && !defined(OMC_MINIMAL_RUNTIME)

static int RTLD_LAZY __attribute__((unused)) = 0;

/** definition of the return data for dladdr().
 */
typedef struct {
  /** Filename of defining DLL or EXE */
  const char *dli_fname;

  /** Load address of the DLL or EXE that defines the object */
  void *dli_fbase;

  /** Name of nearest Symbol, string memory allocated possibly allocated
   *  on the heap. See #dli_salloc;
   */
  const char *dli_sname;

  /** Exact value of nearest symbol (Not implemented on Windows) */
  void *dli_saddr;

  /** Non-zero if the memory for dli_sname was allocated on the heap */
  int dli_salloc;

} Dl_info;

char* mkdtemp(char *tpl);
void* omc_dlopen(const char *filename, int flag);
const char* omc_dlerror(void);
void* omc_dlsym(void *handle, const char *symbol);
int omc_dlclose(void *handle);
int omc_dladdr(void *addr, Dl_info *info);

void* dlopen(const char *filename, int flag);
const char* dlerror(void);
void* dlsym(void *handle, const char *symbol);
int dlclose(void *handle);
int dladdr(void *addr, Dl_info *info);

#endif

#if defined(__MINGW32__) || defined(_MSC_VER)

#if defined(_MSC_VER)

#include <winsock2.h>
#if !defined(PATH_MAX)
#define PATH_MAX MAX_PATH
#endif
char *realpath(const char *path, char resolved_path[PATH_MAX]);

#include <direct.h> /* for getcwd */
#define getcwd _getcwd

#else

#include <limits.h>
#include <stdlib.h>

#endif



#endif

/* The pthread keys of the runtime, on Win32 (omc_msvc.c). pthread_once_t is
 * an INIT_ONCE. */
#if defined(OM_HAVE_PTHREADS) && (defined(_MSC_VER) || defined(OMC_UCRT_RUNTIME))
typedef void *pthread_key_t;
typedef struct { void *ptr; } pthread_once_t;
#define PTHREAD_ONCE_INIT {0}

int pthread_once(pthread_once_t *once, void (*routine)(void));
int pthread_key_create(pthread_key_t *key, void (*destructor)(void *));
void *pthread_getspecific(pthread_key_t key);
int pthread_setspecific(pthread_key_t key, const void *value);
#endif

#ifdef __cplusplus
}
#endif

#endif

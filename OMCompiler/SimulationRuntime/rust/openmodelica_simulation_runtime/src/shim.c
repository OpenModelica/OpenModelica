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

/* va_list formatting for the Rust simulation runtime.
 *
 * Rust cannot express C varargs, so the `omc_assert_*` entry points are defined
 * here and hand the formatted message to Rust (src/support.rs); build.rs names
 * them for the linker, since a cdylib exports only the symbols Rust itself
 * defines.
 *
 * Deliberately includes no OpenModelica header: the layouts it needs come from
 * Rust as offsets (`omr_td_off_*`, filled from `offset_of!` in abi.rs) or, for
 * `FILE_INFO`, as a copy of the mirror. tests/abi_layout.rs checks both.
 */

#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

/* Byte offsets inside threadData_t, from the Rust mirror. */
extern const size_t omr_td_off_error_stage;

#define TD_INT(td, off) (*(int *)((char *)(td) + (off)))

extern void omc_error_raise(void *threadData);
extern int omc_error_take(void *threadData);

/* The `stdout` the generated code and libOpenModelicaRuntimeC buffer through: a
 * macro over a differently-named object on each libc, so Rust cannot name it. */
FILE *omr_stdout(void) { return stdout; }

/* `vsnprintf` into a fresh buffer the caller frees. */
static char *omr_vformat(const char *msg, va_list ap) {
  va_list copy;
  va_copy(copy, ap);
  int n = vsnprintf(NULL, 0, msg, copy);
  va_end(copy);
  if (n < 0) return NULL;
  char *buf = (char *)malloc((size_t)n + 1);
  if (!buf) return NULL;
  vsnprintf(buf, (size_t)n + 1, msg, ap);
  return buf;
}

/* Run `call` at error `stage`, which decides how a model error is reported. The
 * error is raised for the caller to take. */
#define OMR_STAGE_CALL(call)                                          \
  do {                                                                \
    int saved_stage_ = TD_INT(threadData, omr_td_off_error_stage);    \
    TD_INT(threadData, omr_td_off_error_stage) = stage;               \
    call;                                                             \
    TD_INT(threadData, omr_td_off_error_stage) = saved_stage_;        \
  } while (0)

/* `f(data, threadData)` at `stage`; returns what `f` returned. */
int omr_protected_call(int (*f)(void *, void *), void *data, void *threadData, int stage) {
  int rc;
  OMR_STAGE_CALL(rc = f(data, threadData));
  return rc;
}

/* `omr_protected_call` for the entry points that take one extra argument. */
int omr_protected_call1(int (*f)(void *, void *, long), void *data, void *threadData, long arg,
                        int stage) {
  int rc;
  OMR_STAGE_CALL(rc = f(data, threadData, arg));
  return rc;
}

/* Ditto for `function_ZeroCrossings(data, threadData, double* gout)`. */
int omr_protected_call_zc(int (*f)(void *, void *, double *), void *data, void *threadData,
                          double *gout, int stage) {
  int rc;
  OMR_STAGE_CALL(rc = f(data, threadData, gout));
  return rc;
}

/* Ditto for `updateTunableParameters(data, threadData, const unsigned char* eqMask)`. */
int omr_protected_call_mask(int (*f)(void *, void *, const unsigned char *), void *data, void *threadData,
                            const unsigned char *mask, int stage) {
  int rc;
  OMR_STAGE_CALL(rc = f(data, threadData, mask));
  return rc;
}

/* Ditto for `function_nextTimeEvent(data, threadData)`, whose result goes to `out`. */
int omr_protected_call_f64(double (*f)(void *, void *), void *data, void *threadData, double *out,
                           int stage) {
  OMR_STAGE_CALL(*out = f(data, threadData));
  return 0;
}

/* `residualFunc` at `stage`. A violated assertion comes back as a raised error;
 * the nonlinear solver rejects the trial. */
int omr_protected_residual(void (*f)(void *, const double *, double *, const int *), void *user,
                           const double *x, double *r, const int *flag, void *threadData,
                           int stage) {
  OMR_STAGE_CALL(f(user, x, r, flag));
  return 0;
}

/* `solveContinuousPart` / `updateIterationExps` at `stage`: the mixed solver's
 * search has to survive a failed equation set the way C's does. */
int omr_protected_call_data(void (*f)(void *), void *data, void *threadData, int stage) {
  OMR_STAGE_CALL(f(data));
  return 0;
}

/* `residualFuncConstraints` -- a casual tearing set's residual, which returns 1
 * for a violated local constraint. */
int omr_protected_residual_con(int (*f)(void *, const double *, double *, const int *), void *user,
                               const double *x, double *r, const int *flag, void *threadData,
                               int stage) {
  int rc;
  OMR_STAGE_CALL(rc = f(user, x, r, flag));
  return rc == -1 ? 1 : rc;
}

/* The `omc_assert_*` entry points, split the way C's own
 * simulation/simulation_omc_assert.c splits them. */

/* Mirrors `FILE_INFO` in src/abi.rs; the entry points take it by value. */
typedef struct {
  const char *filename;
  int lineStart;
  int colStart;
  int lineEnd;
  int colEnd;
  int readonly;
} omr_file_info;

void omr_file_info_layout(size_t *out) {
  out[0] = sizeof(omr_file_info);
  out[1] = offsetof(omr_file_info, filename);
  out[2] = offsetof(omr_file_info, lineStart);
  out[3] = offsetof(omr_file_info, colStart);
  out[4] = offsetof(omr_file_info, lineEnd);
  out[5] = offsetof(omr_file_info, colEnd);
  out[6] = offsetof(omr_file_info, readonly);
}

/* Rust: report the message. */
extern void omr_assert_report(void *threadData, int passed_thread_data, const omr_file_info *info, const char *text);
extern void omr_assert_warning_report(const omr_file_info *info, const char *text);
extern void omr_terminate_report(const omr_file_info *info, const char *text);

#if defined(_WIN32) && !defined(OMR_SHIM_TRAMPOLINES)
#define OMR_EXPORT __declspec(dllexport)
#else
#define OMR_EXPORT
#endif

/* Under OMR_SHIM_TRAMPOLINES the public names belong to the naked functions in
   shim_export.rs, which tail-jump to these. */
#ifdef OMR_SHIM_TRAMPOLINES
#define OMR_ENTRY(name) omr_shim_##name
#else
#define OMR_ENTRY(name) omc_##name
#endif

/* Rust: the calling thread's threadData, for a caller that passed none. */
extern void *omr_thread_data(void);

static void omr_va_assert(void *threadData, const omr_file_info *info, const char *msg, va_list ap) {
  void *td = threadData ? threadData : omr_thread_data();
  char *text = omr_vformat(msg, ap);
  omr_assert_report(td, threadData != NULL, info, text ? text : msg);
  free(text);
  omc_error_raise(td);
}

static void omr_va_assert_warning(const omr_file_info *info, const char *msg, va_list ap) {
  char *text = omr_vformat(msg, ap);
  omr_assert_warning_report(info, text ? text : msg);
  free(text);
}

OMR_EXPORT void OMR_ENTRY(assert_simulation)(void *threadData, omr_file_info info, const char *msg, ...) {
  va_list ap;
  va_start(ap, msg);
  omr_va_assert(threadData, &info, msg, ap);
  va_end(ap);
}

OMR_EXPORT void OMR_ENTRY(assert_simulation_withEquationIndexes)(void *threadData, omr_file_info info,
                                                          const int *indexes, const char *msg, ...) {
  va_list ap;
  (void)indexes;
  va_start(ap, msg);
  omr_va_assert(threadData, &info, msg, ap);
  va_end(ap);
}

OMR_EXPORT void OMR_ENTRY(assert_warning_simulation)(omr_file_info info, const char *msg, ...) {
  va_list ap;
  va_start(ap, msg);
  omr_va_assert_warning(&info, msg, ap);
  va_end(ap);
}

OMR_EXPORT void OMR_ENTRY(assert_warning_simulation_withEquationIndexes)(omr_file_info info,
                                                                  const int *indexes,
                                                                  const char *msg, ...) {
  va_list ap;
  (void)indexes;
  va_start(ap, msg);
  omr_va_assert_warning(&info, msg, ap);
  va_end(ap);
}

OMR_EXPORT void OMR_ENTRY(terminate_simulation)(omr_file_info info, const char *msg, ...) {
  va_list ap;
  char *text;
  va_start(ap, msg);
  text = omr_vformat(msg, ap);
  va_end(ap);
  omr_terminate_report(&info, text ? text : msg);
  free(text);
}

extern void *OpenModelica_uriToFilename_impl(void *threadData, void *uri, const char *resourcesDir);

/* `OpenModelica_uriToFilename_impl(threadData, uri, NULL)`, or NULL where it
 * asserts, e.g. for a package that is not in the class table. */
void *omr_uri_to_filename(void *threadData, void *uri) {
  int stage = 0;
  void *res;
  OMR_STAGE_CALL(res = OpenModelica_uriToFilename_impl(threadData, uri, NULL));
  return omc_error_take(threadData) ? NULL : res;
}

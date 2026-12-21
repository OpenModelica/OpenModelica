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

/*
 * Adrian Pop [Adrian.Pop@liu.se]
 * This file defines the allocation interface of the runtime.
 *
 *
 */

#ifndef OMC_GC_H_
#define OMC_GC_H_
#include "../omc_dll.h"
#include "../util/omc_abi.h"

#if defined(__cplusplus)
extern "C" {
#endif

#include <stdlib.h>
#if defined(OM_HAVE_PTHREADS) && !defined(_MSC_VER) && !defined(OMC_UCRT_RUNTIME)
#include <pthread.h>
#endif
#include <setjmp.h>

#if defined(_MSC_VER)
#include "omc_dll.h"
#include "omc_inline.h"
#include "util/omc_msvc.h"
#elif !defined(DLLDataDirection)
/* Not omc_dll.h: reaching it needs c/ on the include path. */
#define DLLDataDirection
#endif

typedef struct {
  OMC_W(void (*init)(void));
  OMC_W(void* (*malloc)(size_t));
  OMC_W(void* (*malloc_atomic)(size_t));
  OMC_W(char* (*malloc_string)(size_t));
  OMC_W(char* (*malloc_strdup)(const char*));
  OMC_W(int (*collect_a_little)(void));
  OMC_W(void* (*malloc_uncollectable)(size_t));
  OMC_W(void (*free_uncollectable)(void*));
  OMC_W(void* (*malloc_string_persist)(size_t));
  OMC_W(void (*free_string_persist)(void*));
} omc_alloc_interface_t;

DLLDataDirection extern omc_alloc_interface_t omc_alloc_interface;
DLLDataDirection extern omc_alloc_interface_t omc_alloc_interface_rc;

/*
 * ERROR_STAGE defines different
 * stages where an assertion can be triggered.
 *
 */
typedef enum {
  ERROR_UNKOWN = 0,
  ERROR_SIMULATION,
  ERROR_INTEGRATOR,
  ERROR_NONLINEARSOLVER,
  ERROR_EVENTSEARCH,
  ERROR_EVENTHANDLING,
  ERROR_OPTIMIZE,
  ERROR_MAX
} errorStage;

/* Thread-specific data passed around in most functions.
 * It is also possible to fetch it using pthread_getspecific (mostly for external functions that were not passed the pointer) */
typedef struct threadData_s {
  OMC_W(jmp_buf *mmc_jumper);
  OMC_W(jmp_buf *mmc_stack_overflow_jumper);
  OMC_W(void *simulationData); /* DATA *, for functions that only get threadData */
  OMC_W(void *fmiComponent);   /* ModelInstance * of an FMU */
  OMC_W(void *uriLookup);      /* OpenModelica_updateUriMapping */
/*
 * simulationJumpBufer:
 *  Jump-buffer to handle simulation error
 *  like asserts or divisions by zero.
 *
 * currentJumpStage:
 *   define which simulation jump buffer
 *   is currently used.
 */
  OMC_W(jmp_buf *globalJumpBuffer);
  OMC_W(jmp_buf *simulationJumpBuffer);
  errorStage currentErrorStage;
  OMC_W(void *stackBottom); /* Actually offset 64 kB from bottom, just to never reach the bottom */
  int errorState; /* A raised error, waiting to be returned; see OMC_ERROR_RAISE */
  /* Set only while an external function runs: its ModelicaError must land at
     the wrapper, not the solver. */
  OMC_W(jmp_buf *externalJumpBuffer);
  int solveFlagsIndex; /* 0: the flags in SIMULATION_INFO; i: workerSolveFlags[i-1] */
} threadData_t;

typedef threadData_t OpenModelica_threadData_ThreadData;

/* Both runtimes jump for throwStreamPrint and stack overflow; a simulation
   also returns raised errors, so a solver recovering has to handle both. */
#define OMC_TRY_INTERNAL(X) { jmp_buf new_mmc_jumper, *old_jumper __attribute__((unused)) = threadData->X; threadData->X = &new_mmc_jumper; if (setjmp(new_mmc_jumper) == 0) {
#define OMC_CATCH_INTERNAL(X) } threadData->X = old_jumper;}
/* A block: generated code emits this without a terminating semicolon. */
#define OMC_THROW_INTERNAL() {longjmp(*threadData->mmc_jumper,1);}
#define OMC_INIT(X) pthread_once(&mmc_init_once, mmc_init)
#define OMC_TRY_TOP() { threadData_t threadDataOnStack = {0}, *oldThreadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key), *threadData = &threadDataOnStack; pthread_setspecific(mmc_thread_data_key,threadData); mmc_init_stackoverflow_fast(threadData, oldThreadData); OMC_TRY_INTERNAL(mmc_jumper) threadData->mmc_stack_overflow_jumper = threadData->mmc_jumper;
#define OMC_TRY_TOP_INTERNAL() { threadData_t *oldThreadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key); pthread_setspecific(mmc_thread_data_key,threadData); mmc_init_stackoverflow_fast(threadData, oldThreadData); OMC_TRY_INTERNAL(mmc_jumper) threadData->mmc_stack_overflow_jumper = threadData->mmc_jumper;
#define OMC_RESTORE_INTERNAL(X) threadData->X = old_jumper;
#define OMC_SO() mmc_check_stackoverflow(threadData)

/* A raised error is returned, not thrown, so that no frame is skipped and every
   release still runs. */
#define OMC_ERROR_RAISE()   ((void) (threadData->errorState = 1))
#if defined(__GNUC__) || defined(__clang__)
#define OMC_ERROR_RAISED()  (__builtin_expect(threadData->errorState != 0, 0))
#else
#define OMC_ERROR_RAISED()  (threadData->errorState != 0)
#endif
#define OMC_ERROR_CLEAR()   ((void) (threadData->errorState = 0))
/* A raised error that ends the simulation: the step is not retried. */
#define OMC_ERROR_RAISE_FATAL() ((void) (threadData->errorState = 2))
#define OMC_ERROR_FATAL()   (threadData->errorState == 2)
/* Needs a _return: label in scope. */
#define OMC_ERROR_CHECK()   do { if (OMC_ERROR_RAISED()) { goto _return; } } while (0)
/* The runtime's own call sites, which have nothing to release. Never inside an
   OMC_TRY_INTERNAL block: leaving one without its catch strands the jumper. */
#define OMC_ERROR_CHECK_RETURN(X) do { if (OMC_ERROR_RAISED()) { return (X); } } while (0)
/* An external function's ModelicaError, once the wrapper caught the jump and
   gave back what the call allocated. */
void omc_external_error(threadData_t *threadData);
#define OMC_EXTERNAL_ERROR() omc_external_error(threadData)
#define OMC_TRY_STACK() { jmp_buf *oldMMCJumper = threadData->mmc_jumper; { OMC_TRY_INTERNAL(mmc_stack_overflow_jumper) threadData->mmc_stack_overflow_jumper = &new_mmc_jumper;
#define OMC_CATCH_STACK() OMC_CATCH_INTERNAL(mmc_stack_overflow_jumper) } threadData->mmc_jumper = oldMMCJumper; }
#define OMC_ELSE() } else { threadData->mmc_jumper = old_jumper;
#define OMC_ELSE_STACK() } else { threadData->mmc_jumper = oldMMCJumper; threadData->mmc_stack_overflow_jumper = old_jumper;
#define OMC_CATCH_TOP(X) pthread_setspecific(mmc_thread_data_key,oldThreadData); } else {pthread_setspecific(mmc_thread_data_key,oldThreadData);X;}}}
#define OMC_THROW() {threadData_t *td_ = (threadData_t*)pthread_getspecific(mmc_thread_data_key); longjmp(*td_->mmc_jumper,1);} /* needs util/omc_init.h at the use site */

#include "../util/omc_stackoverflow.h"
#include "../util/omc_init.h"
void mmc_do_out_of_memory(void) __attribute__ ((noreturn));
#define GC_RETURN_REPORT_ALLOC_FAILED(X) { void *res = (X); \
  if (0==res) { \
    mmc_do_out_of_memory(); \
  } \
  return res; }
static inline void* mmc_check_out_of_memory(void *ptr)
{
  if (0==ptr) {
    mmc_do_out_of_memory();
  }
  return ptr;
}

#define OMC_STATIC_ALLOC_IFACE omc_alloc_interface_rc

#if !defined(OMC_NO_GC_MAPPING)
#define GC_init                           OMC_STATIC_ALLOC_IFACE.init
#define GC_malloc                         OMC_STATIC_ALLOC_IFACE.malloc
#define GC_malloc_atomic                  OMC_STATIC_ALLOC_IFACE.malloc_atomic
#define GC_strdup                         OMC_STATIC_ALLOC_IFACE.malloc_strdup
#define GC_collect_a_little_or_not        OMC_STATIC_ALLOC_IFACE.collect_a_little
#define GC_malloc_uncollectable           OMC_STATIC_ALLOC_IFACE.malloc_uncollectable
/* GC_free means "dead now", not "free an uncollectable block". */
#define GC_free                           omc_rc_release
#define nofree                            OMC_STATIC_ALLOC_IFACE.free_string_persist
#define GC_malloc_atomic_ignore_off_page  OMC_STATIC_ALLOC_IFACE.malloc_atomic
#endif

#include "../openmodelica_types.h"

/* global roots size */
#define MMC_GC_GLOBAL_ROOTS_SIZE 1024

struct mmc_GC_state_type /* the structure of GC state */
{
  modelica_metatype       global_roots[MMC_GC_GLOBAL_ROOTS_SIZE]; /* the global roots ! */
};
typedef struct mmc_GC_state_type mmc_GC_state_type;
DLLDataDirection extern mmc_GC_state_type* mmc_GC_state;

/* tag the free reqion as a free object with 250 ctor*/
#define MMC_FREE_OBJECT_CTOR           200
#define MMC_TAG_AS_FREE_OBJECT(p, sz)  (((struct mmc_header*)p)->header = MMC_STRUCTHDR(sz, MMC_FREE_OBJECT_CTOR))

#if !defined(OMC_NO_GC_MAPPING)
static inline void mmc_GC_init(void)
{
  GC_init();
}

static inline void mmc_GC_init_default(void)
{
  mmc_GC_init();
}

#define mmc_GC_clear(void)
#define mmc_GC_collect(local_GC_state)

static inline void* mmc_alloc_words_atomic(unsigned int nwords) {
  GC_RETURN_REPORT_ALLOC_FAILED(GC_malloc_atomic((nwords) * sizeof(void*)));
}

static inline void* mmc_alloc_words(unsigned int nwords) {
  GC_RETURN_REPORT_ALLOC_FAILED(GC_malloc((nwords) * sizeof(void*)));
}

/* for arrays only */
static inline void* mmc_alloc_words_atomic_ignore_off_page(unsigned int nwords) {
  GC_RETURN_REPORT_ALLOC_FAILED(GC_malloc_atomic_ignore_off_page((nwords) * sizeof(void*)));
}

/* for arrays only */
static inline void* mmc_alloc_words_ignore_off_page(unsigned int nwords) {
  GC_RETURN_REPORT_ALLOC_FAILED(GC_malloc_atomic_ignore_off_page((nwords) * sizeof(void*)));
}
#endif

#include "omc_rc.h"
#include "omc_alloc.h"

#if defined(__cplusplus)
}
#endif

#endif /* #define OMC_GC_H_ */

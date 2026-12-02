/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

/*
 * Runtime error interception shims for the wasm-jit simulation host, which
 * calls external C functions natively. A `ModelicaError`/`ModelicaFormatError`,
 * an `omc_assert` and a `ModelicaMessage`/`ModelicaWarning` inside one must
 * reach the host instead of the runtime's own handlers. The `va_list`
 * formatting cannot be expressed in stable Rust, hence this C file.
 */
#include <stdarg.h>
#include <stdio.h>

/* Defined in Rust (ErrorExt.rs): append a RUNTIME/error message to the buffer. */
extern void omrs_add_runtime_error(const char *msg);

/*
 * Position-carrying variant, for `omc_assert` (which passes a FILE_INFO). With
 * an empty filename and zero positions it renders as `Error: <msg>`; otherwise
 * `[file:lineStart:colStart-lineEnd:colEnd:...] Error: <msg>`.
 */
extern void omrs_add_runtime_error_pos(const char *msg, const char *filename,
                                       int sline, int scol, int eline, int ecol,
                                       int read_only);

typedef void (*omrs_err_fn)(const char *);
typedef void (*omrs_verr_fn)(const char *, va_list);

/*
 * Panic-mode interception, for the wasm-jit / FFI *simulation* host. The
 * simulation runtime's `ModelicaError` throw is a `longjmp` into a jump buffer
 * that the JIT host never set up — so calling the original would segfault. In
 * Rust mode we own the throw instead: the shim records the message (through
 * the buffer hooks above) and then calls `omrs_runtime_abort`, a Rust
 * `extern "C-unwind"` function that raises a Rust panic. The panic unwinds
 * through the external C frames (Itanium unwind tables) back to a
 * `catch_unwind` around the libffi call (see `sim_runtime_wasmtime::call_external`).
 */
extern void omrs_runtime_abort(void); /* Rust: panics; never returns */

static void omrs_modelica_error_panic(const char *msg) {
  omrs_add_runtime_error(msg);
  omrs_runtime_abort();
}

static void omrs_modelica_vformat_error_panic(const char *fmt, va_list ap) {
  char buf[8192];
  vsnprintf(buf, sizeof(buf), fmt, ap);
  omrs_add_runtime_error(buf);
  omrs_runtime_abort();
}

/* Install panic-mode ModelicaError/ModelicaVFormatError shims into the slots. */
void omrs_install_modelica_error_panic(omrs_err_fn *err_slot, omrs_verr_fn *verr_slot) {
  if (err_slot) {
    *err_slot = omrs_modelica_error_panic;
  }
  if (verr_slot) {
    *verr_slot = omrs_modelica_vformat_error_panic;
  }
}

/*
 * `omc_assert` interception: append a RUNTIME/error message (with the
 * assertion's source position) to the buffer, *without* the default
 * `omc_assert_function`'s stderr print (`[..]Modelica Assert: ..!`).
 *
 * `omrs_file_info` must match the runtime's `FILE_INFO`
 * (util/omc_error.h): a by-value second argument to `omc_assert`.
 */
typedef struct {
  const char *filename;
  int lineStart;
  int colStart;
  int lineEnd;
  int colEnd;
  int readonly;
} omrs_file_info;

typedef void (*omrs_assert_fn)(void * /*threadData*/, omrs_file_info, const char *, ...);

/* Panic-mode omc_assert (simulation host): report with position, then panic. */
static void omrs_omc_assert_panic(void *threadData, omrs_file_info info, const char *msg, ...) {
  (void) threadData;
  char buf[8192];
  va_list ap;
  va_start(ap, msg);
  vsnprintf(buf, sizeof(buf), msg, ap);
  va_end(ap);
  omrs_add_runtime_error_pos(buf, info.filename, info.lineStart, info.colStart,
                             info.lineEnd, info.colEnd, info.readonly);
  omrs_runtime_abort();
}

void omrs_install_omc_assert_panic(omrs_assert_fn *assert_slot) {
  if (assert_slot) {
    *assert_slot = omrs_omc_assert_panic;
  }
}

/*
 * `ModelicaMessage` / `ModelicaWarning` interception for the wasm-jit
 * simulation host. An external function's message would otherwise reach the
 * runtime's `va_infoStreamPrint(OMC_LOG_STDOUT, ...)`, a stream the compiler
 * process never enables, so `Streams.print` output vanished. The shims render
 * the message and offer it to the hook installed below; anything not taken goes
 * to the original.
 */
typedef void (*omrs_vmsg_fn)(const char *, va_list);
typedef int (*omrs_msg_hook_fn)(const char *);

static omrs_vmsg_fn omrs_orig_vformat_message = 0;
static omrs_vmsg_fn omrs_orig_vformat_warning = 0;
static omrs_msg_hook_fn omrs_message_hook = 0;
static omrs_msg_hook_fn omrs_warning_hook = 0;

static void omrs_modelica_vformat_message(const char *fmt, va_list ap) {
  char buf[8192];
  va_list ap2;
  va_copy(ap2, ap);
  vsnprintf(buf, sizeof(buf), fmt, ap2);
  va_end(ap2);
  if (!(omrs_message_hook && omrs_message_hook(buf)) && omrs_orig_vformat_message) {
    omrs_orig_vformat_message(fmt, ap);
  }
}

static void omrs_modelica_vformat_warning(const char *fmt, va_list ap) {
  char buf[8192];
  va_list ap2;
  va_copy(ap2, ap);
  vsnprintf(buf, sizeof(buf), fmt, ap2);
  va_end(ap2);
  if (!(omrs_warning_hook && omrs_warning_hook(buf)) && omrs_orig_vformat_warning) {
    omrs_orig_vformat_warning(fmt, ap);
  }
}

/* The slots are the runtime's `OpenModelica_ModelicaVFormat{Message,Warning}`
   function-pointer variables (dlsym'd in
   dynload::install_modelica_message_interception, which also supplies the
   hooks — they live in the simulation host's crate, which this one does not
   link against). */
void omrs_install_modelica_message(omrs_vmsg_fn *msg_slot, omrs_vmsg_fn *warn_slot,
                                   omrs_msg_hook_fn msg_hook, omrs_msg_hook_fn warn_hook) {
  omrs_message_hook = msg_hook;
  omrs_warning_hook = warn_hook;
  if (msg_slot) {
    omrs_orig_vformat_message = *msg_slot;
    *msg_slot = omrs_modelica_vformat_message;
  }
  if (warn_slot) {
    omrs_orig_vformat_warning = *warn_slot;
    *warn_slot = omrs_modelica_vformat_warning;
  }
}

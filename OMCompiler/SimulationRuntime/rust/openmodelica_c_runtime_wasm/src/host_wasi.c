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


/* What the C runtime uses and wasi-libc does not have, and the monotonic clock
 * from the host. Linked ahead of libc, whose definitions it replaces. */

#include <errno.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <wasi/api.h>

__attribute__((import_module("omc_clock"), import_name("now_ms"))) double omc_host_now_ms(void);

/* The clock of WASI goes through the memory of the module. The timers of
 * LOG_STATS and the profiling read this one around each callback. */
int clock_gettime(clockid_t id, struct timespec *ts)
{
  if (id == CLOCK_MONOTONIC) {
    const double ms = omc_host_now_ms();
    ts->tv_sec = (time_t) (ms * 1e-3);
    ts->tv_nsec = (long) ((ms - 1e3 * (double) ts->tv_sec) * 1e6);
  } else {
    __wasi_timestamp_t t;
    const __wasi_errno_t error = __wasi_clock_time_get(__WASI_CLOCKID_REALTIME, 1, &t);
    if (error) {
      errno = error;
      return -1;
    }
    ts->tv_sec = t / 1000000000;
    ts->tv_nsec = t % 1000000000;
  }
  return 0;
}

/* That of wasi-libc keeps ".." in the working directory, so that a directory left
 * with chdir("..") must continue to exist. */
extern char *__wasilibc_cwd;
int chdir(const char *path)
{
  static char *allocated;
  struct stat status;
  char *cwd;

  if (stat(path, &status)) {
    return -1;
  }
  if (!S_ISDIR(status.st_mode)) {
    errno = ENOTDIR;
    return -1;
  }
  cwd = realpath(path, NULL);
  if (!cwd) {
    return -1;
  }
  free(allocated);
  __wasilibc_cwd = allocated = cwd;
  return 0;
}

/* ddaskr.c declares it as int and daux.c defines it as void, which is a trap in
 * wasm: build.rs renames the definition. */
void omc_daskr_str_copy(char *a, char *b, int la, int lb);
int _daskr_str_copy(char *a, char *b, int la, int lb)
{
  omc_daskr_str_copy(a, b, la, lb);
  return 0;
}

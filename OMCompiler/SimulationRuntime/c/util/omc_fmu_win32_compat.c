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

/* What an FMU DLL that lld links without the MSVC C runtime needs besides
 * omc_mingw_compat.c: the TLS directory of __declspec(thread) data and the
 * pthread functions of the runtime, on fiber local storage. */

#include <errno.h>
#include <windows.h>

ULONG _tls_index = 0;

#pragma section(".tls", read, write)
#pragma section(".tls$ZZZ", read, write)
#pragma section(".CRT$XLA", long, read)
#pragma section(".CRT$XLZ", long, read)
#pragma section(".rdata$T", long, read)

__declspec(allocate(".tls")) char _tls_start = 0;
__declspec(allocate(".tls$ZZZ")) char _tls_end = 0;
__declspec(allocate(".CRT$XLA")) PIMAGE_TLS_CALLBACK __xl_a = 0;
__declspec(allocate(".CRT$XLZ")) PIMAGE_TLS_CALLBACK __xl_z = 0;

__declspec(allocate(".rdata$T")) const IMAGE_TLS_DIRECTORY _tls_used = {
  (ULONG_PTR)&_tls_start, (ULONG_PTR)&_tls_end, (ULONG_PTR)&_tls_index, (ULONG_PTR)(&__xl_a + 1), 0, 0
};

/* PThreads4W's pthread_key_t is a pointer and its pthread_once_t starts with
 * 8 zero bytes, which are an INIT_ONCE here. */
typedef void *omc_pthread_key_t;

static BOOL CALLBACK omc_once_call(PINIT_ONCE once, PVOID routine, PVOID *context)
{
  ((void (*)(void))routine)();
  return TRUE;
}

int pthread_once(void *once, void (*routine)(void))
{
  return InitOnceExecuteOnce((PINIT_ONCE)once, omc_once_call, (PVOID)routine, NULL) ? 0 : EINVAL;
}

int pthread_key_create(omc_pthread_key_t *key, void (*destructor)(void *))
{
  DWORD index = FlsAlloc((PFLS_CALLBACK_FUNCTION)destructor);
  if (index == FLS_OUT_OF_INDEXES) {
    return EAGAIN;
  }
  *key = (omc_pthread_key_t)(ULONG_PTR)(index + 1);
  return 0;
}

void *pthread_getspecific(omc_pthread_key_t key)
{
  return FlsGetValue((DWORD)((ULONG_PTR)key - 1));
}

int pthread_setspecific(omc_pthread_key_t key, const void *value)
{
  return FlsSetValue((DWORD)((ULONG_PTR)key - 1), (PVOID)value) ? 0 : EINVAL;
}

/* MSVCRT.lib's alias of the setjmp of vcruntime140.dll. */
#pragma comment(linker, "/alternatename:_setjmp=__intrinsic_setjmp")

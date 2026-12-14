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

/* What object files of the MSVC build refer to in the MSVC C runtime, for a
 * linker that links them without it: MinGW (toolchain.txt, --target=clang)
 * and omc's lld link of a model DLL. */

#include <intrin.h>

int _fltused = 0x9875;
unsigned __int64 __security_cookie = 0x00002B992DDFA232;

void __security_check_cookie(unsigned __int64 cookie)
{
  if (cookie != __security_cookie) {
    __fastfail(2 /* FAST_FAIL_STACK_COOKIE_CHECK_FAILURE */);
  }
}

#if defined(__clang__) && defined(_M_X64)
/* Touches each page of the RAX bytes below the stack pointer of the caller, in
 * order, so that the guard page grows the stack. Keeps all registers, as
 * ___chkstk_ms of libgcc and compiler-rt; omc's lld link has neither. */
__asm__(".att_syntax\n"
        ".globl __chkstk\n"
        "__chkstk:\n"
        "\tpushq %rcx\n"
        "\tpushq %rax\n"
        "\tcmpq $0x1000, %rax\n"
        "\tleaq 24(%rsp), %rcx\n"
        "\tjb .Lomc_chkstk_done\n"
        ".Lomc_chkstk_loop:\n"
        "\tsubq $0x1000, %rcx\n"
        "\ttestq %rcx, (%rcx)\n"
        "\tsubq $0x1000, %rax\n"
        "\tcmpq $0x1000, %rax\n"
        "\tja .Lomc_chkstk_loop\n"
        ".Lomc_chkstk_done:\n"
        "\tsubq %rax, %rcx\n"
        "\ttestq %rcx, (%rcx)\n"
        "\tpopq %rax\n"
        "\tpopq %rcx\n"
        "\tret\n");
#endif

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


/* The part of Ipopt's C interface that the optimization uses, from the host:
 * the native Ipopt, or in a browser none and CreateIpoptProblem returns NULL. */

#ifndef OMC_IP_STD_C_INTERFACE_H
#define OMC_IP_STD_C_INTERFACE_H

#include <stdbool.h>

typedef double ipnumber;
typedef int ipindex;
typedef double Number;
typedef int Index;
typedef int Int;
typedef bool Bool;
typedef void *UserDataPtr;
typedef struct IpoptProblemInfo *IpoptProblem;

enum ApplicationReturnStatus {
  Solve_Succeeded = 0,
  Solved_To_Acceptable_Level = 1
};

typedef bool (*Eval_F_CB)(ipindex n, ipnumber *x, bool new_x, ipnumber *obj_value, UserDataPtr user_data);
typedef bool (*Eval_Grad_F_CB)(ipindex n, ipnumber *x, bool new_x, ipnumber *grad_f, UserDataPtr user_data);
typedef bool (*Eval_G_CB)(ipindex n, ipnumber *x, bool new_x, ipindex m, ipnumber *g, UserDataPtr user_data);
typedef bool (*Eval_Jac_G_CB)(ipindex n, ipnumber *x, bool new_x, ipindex m, ipindex nele_jac, ipindex *iRow,
                              ipindex *jCol, ipnumber *values, UserDataPtr user_data);
typedef bool (*Eval_H_CB)(ipindex n, ipnumber *x, bool new_x, ipnumber obj_factor, ipindex m, ipnumber *lambda,
                          bool new_lambda, ipindex nele_hess, ipindex *iRow, ipindex *jCol, ipnumber *values,
                          UserDataPtr user_data);

#define OMC_IPOPT_IMPORT(name) __attribute__((import_module("omc_ipopt"), import_name(#name)))

OMC_IPOPT_IMPORT(CreateIpoptProblem) IpoptProblem CreateIpoptProblem(
    ipindex n, ipnumber *x_L, ipnumber *x_U, ipindex m, ipnumber *g_L, ipnumber *g_U, ipindex nele_jac,
    ipindex nele_hess, ipindex index_style, Eval_F_CB eval_f, Eval_G_CB eval_g, Eval_Grad_F_CB eval_grad_f,
    Eval_Jac_G_CB eval_jac_g, Eval_H_CB eval_h);
OMC_IPOPT_IMPORT(FreeIpoptProblem) void FreeIpoptProblem(IpoptProblem ipopt_problem);
OMC_IPOPT_IMPORT(AddIpoptStrOption) bool AddIpoptStrOption(IpoptProblem ipopt_problem, const char *keyword,
                                                           const char *val);
OMC_IPOPT_IMPORT(AddIpoptNumOption) bool AddIpoptNumOption(IpoptProblem ipopt_problem, const char *keyword,
                                                           ipnumber val);
OMC_IPOPT_IMPORT(AddIpoptIntOption) bool AddIpoptIntOption(IpoptProblem ipopt_problem, const char *keyword,
                                                           ipindex val);
OMC_IPOPT_IMPORT(IpoptSolve) enum ApplicationReturnStatus IpoptSolve(
    IpoptProblem ipopt_problem, ipnumber *x, ipnumber *g, ipnumber *obj_val, ipnumber *mult_g, ipnumber *mult_x_L,
    ipnumber *mult_x_U, UserDataPtr user_data);

#endif

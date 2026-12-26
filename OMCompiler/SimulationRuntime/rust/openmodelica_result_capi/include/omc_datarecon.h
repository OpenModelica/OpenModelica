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


/* Data reconciliation (-reconcile, -reconcileBoundaryConditions and
 * -reconcileState) by the Rust crate openmodelica_datarecon, for the C
 * simulation runtime (dataReconciliation.c). Exported by libomc_result. */
#ifndef OMC_DATARECON_H
#define OMC_DATARECON_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct omc_datarecon_variable {
  const char *name;
  const char *display_unit;
  const char *comment;
} omc_datarecon_variable;

typedef struct omc_datarecon_info {
  const char *prefix; /* of every file name */
  const char *model_name;
  const char *model_file;
  const char *model_dir;
  const char *version; /* of OpenModelica */
  const omc_datarecon_variable *measured;
  size_t n_measured;
  const omc_datarecon_variable *unmeasured;
  size_t n_unmeasured;
  size_t n_setc; /* auxiliary conditions */
  size_t n_related_boundary; /* related boundary conditions */
} omc_datarecon_info;

/* The simulation flags; a string is NULL if its flag is not given. */
typedef struct omc_datarecon_options {
  int reconcile;
  int boundary;
  int state;
  int log_jac;
  const char *sx;
  const char *sx_path; /* sx and cx after the lookup of modelica:// */
  const char *cx;
  const char *cx_path;
  const char *eps;
  const char *input_path;
  const char *output_path;
} omc_datarecon_options;

enum { OMC_DATARECON_INFO = 0, OMC_DATARECON_WARNING = 1, OMC_DATARECON_ERROR = 2 };

typedef struct omc_datarecon_model {
  void *model; /* the first argument of the functions */
  /* Solves the model for the n values of the measured variables and sets setc
   * and setb. Returns 1 on success. */
  int (*solve)(void *model, const double *measured, size_t n);
  const double *setc;
  const double *setb;
  /* The column-major Jacobian F, or H if h is 1. NULL if the model does not have
   * it. The next call may overwrite the values. */
  const double *(*jacobian)(void *model, int h, size_t *rows, size_t *cols);
  void (*log)(void *model, int level, const char *message);
} omc_datarecon_model;

/* Runs the procedures that the flags select. Returns 1 on success. */
int omc_datarecon_run(const omc_datarecon_info *info, const omc_datarecon_options *options, const omc_datarecon_model *model);
/* Writes the error report of a simulation that failed. */
void omc_datarecon_report_run_failure(const omc_datarecon_info *info, const omc_datarecon_options *options, const omc_datarecon_model *model);

#ifdef __cplusplus
}
#endif

#endif

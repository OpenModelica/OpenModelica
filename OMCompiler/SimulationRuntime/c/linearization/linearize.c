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

#include "util/omc_error.h"
#include "util/omc_file.h"
#include "util/omc_str_utils.h"
#include "simulation_data.h"
#include "openmodelica_func.h"
#include "simulation/arrayIndex.h"
#include "simulation/solver/external_input.h"
#include "simulation/options.h"
#include "simulation/solver/model_help.h"
#include "linearize.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* How to write a matrix or a vector (a matrix with one row). */
struct arrayFormat
{
  const char *colSeparator;
  const char *rowSeparator;
  const char *prefix;
  const char *suffix;
  const char *empty;
};

/* Returns the column-major `array` as a string to free with free(). */
static char* array2string(const double* array, int row, int col, const struct arrayFormat *format)
{
  /* 24: the longest "%.16g" */
  const size_t length = (size_t) row * col * (24 + strlen(format->colSeparator) + strlen(format->rowSeparator))
                        + strlen(format->prefix) + strlen(format->suffix) + strlen(format->empty) + 1;
  char *retVal = (char*) mmc_check_out_of_memory(malloc(length));
  char *end = retVal;
  int i, j;

  if (row == 0 || col == 0)
  {
    strcpy(retVal, format->empty);
    return retVal;
  }

  end += sprintf(end, "%s", format->prefix);
  for (i = 0; i < row; i++)
  {
    for (j = 0; j < col; j++)
    {
      end += sprintf(end, "%.16g%s", array[i + (size_t) j * row],
                     j + 1 < col ? format->colSeparator : i + 1 < row ? format->rowSeparator : "");
    }
  }
  strcpy(end, format->suffix);
  return retVal;
}

int functionODE_residual(DATA* data, threadData_t *threadData, double *dx, double *dy, double *dz)
{
    long i;

    /* debug */
    /* printCurrentStatesVector(OMC_LOG_JAC, y, data, data->localData[0]->timeValue); */

    /* read input vars */
    externalInputUpdate(data);
    data->callback->input_function(data, threadData);

    /* eval input vars */
    data->callback->functionODE(data, threadData);

    /* eval algebraic vars */
    data->callback->functionAlgebraics(data, threadData);

    /* eval output vars */
    data->callback->output_function(data, threadData);

    /* get the difference between the temp_xd(=localData->statesDerivatives)
     and xd(=statesDerivativesBackup) */
    for(i=0; i < data->modelData->nStates; i++)
    {
        dx[i] = data->localData[0]->realVars[data->modelData->nStates + i];
    }
    for(i=0; i < data->modelData->nOutputVars; i++)
    {
        dy[i] = data->simulationInfo->outputVars[i];
    }
    if(dz){
        for(i=0; i < (data->modelData->nVariablesReal - 2*data->modelData->nStates); i++)
        {
            dz[i] = data->localData[0]->realVars[2*data->modelData->nStates + i];
        }
    }

    return 0;
}

/*  Calculate the jacobian matrix by numerical finite difference */
int functionJacAC_num(DATA* data, threadData_t *threadData, double *matrixA, double *matrixC, double *matrixCz)
{
    const double delta_h = numericalDifferentiationDeltaXlinearize;
    double delta_hh;
    double xsave;

    double* x;

    int i,j,k;

    int do_data_recovery = 0;

    int size_A = data->modelData->nStates;
    int size_C = data->modelData->nOutputVars;
    int size_z = data->modelData->nVariablesReal - 2*data->modelData->nStates;

    double* x0 = (double*)calloc(size_A,sizeof(double));
    double* y0 = (double*)calloc(size_C,sizeof(double));
    double* x1 = (double*)calloc(size_A,sizeof(double));
    double* y1 = (double*)calloc(size_C,sizeof(double));
    double* z0 = 0;
    double* z1 = 0;
    double *xScaling = (double*)calloc(size_A,sizeof(double));

    assertStreamReturn(threadData,0!=x0, -1,"calloc failed");
    assertStreamReturn(threadData,0!=y0, -1,"calloc failed");
    assertStreamReturn(threadData,0!=x1, -1,"calloc failed");
    assertStreamReturn(threadData,0!=y1, -1,"calloc failed");

    if(matrixCz){
        do_data_recovery = 1;
    }

    if(do_data_recovery > 0){
        z0 = (double*)calloc(size_z,sizeof(double));
        z1 = (double*)calloc(size_z,sizeof(double));
        assertStreamReturn(threadData,0!=z0, -1,"calloc failed");
        assertStreamReturn(threadData,0!=z1, -1,"calloc failed");
    }

    functionODE_residual(data, threadData, x0, y0, z0);

    x = data->localData[0]->realVars;

    /* use actually value for xScaling */
    for (i = 0; i < size_A; i++) {
        modelica_real nominal = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, VAR_KIND_STATE, i);
        xScaling[i] = fmax(nominal, fabs(x[i]));
    }

    /* solverData->f1 must be set outside this function based on x */
    for(i = 0; i < size_A; i++) {
        xsave = x[i];
        delta_hh = delta_h * (fabs(xsave) + 1.0);
        if (xsave + delta_hh >= getMaxFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, VAR_KIND_VARIABLE, i)) {
          delta_hh *= -1;
        }
        x[i] += delta_hh / xScaling[i];
        /* Calculate scaled difference quotient */
        delta_hh = 1. / delta_hh * xScaling[i];

        functionODE_residual(data, threadData, x1, y1, z1);

        for(j = 0; j < size_A; j++) {
            k = i * size_A + j;
            matrixA[k] = (x1[j] - x0[j]) * delta_hh;
        }
        for(j = 0; j < size_C; j++) {
            k = i * size_C + j;
            matrixC[k] = (y1[j] - y0[j]) * delta_hh;
        }
        if(do_data_recovery > 0){
            for(j = 0; j < size_z; j++) {
                k = i * size_z + j;
                matrixCz[k] = (z1[j] - z0[j]) * delta_hh;
            }
        }
        x[i] = xsave;
    }

    free(xScaling);
    free(x0);
    free(y0);
    free(x1);
    free(y1);
    if(do_data_recovery > 0){
        free(z0);
        free(z1);
    }

    return 0;
}

int functionJacBD_num(DATA* data, threadData_t *threadData, double *matrixB, double *matrixD, double *matrixDz)
{
    const double delta_h = numericalDifferentiationDeltaXlinearize;
    double delta_hh;
    double usave;
    double* u;

    int i,j,k;

    int do_data_recovery = 0;
    if(matrixDz){
        do_data_recovery = 1;
    }

    int size_x = data->modelData->nStates;
    int size_u = data->modelData->nInputVars;
    int size_y = data->modelData->nOutputVars;
    int size_z = data->modelData->nVariablesReal - 2*data->modelData->nStates;
    double* x0 = (double*)calloc(size_x,sizeof(double));
    double* y0 = (double*)calloc(size_y,sizeof(double));
    double* x1 = (double*)calloc(size_x,sizeof(double));
    double* y1 = (double*)calloc(size_y,sizeof(double));
    double* z0 = 0;
    double* z1 = 0;

    assertStreamReturn(threadData,0!=x0, -1,"calloc failed");
    assertStreamReturn(threadData,0!=y0, -1,"calloc failed");
    assertStreamReturn(threadData,0!=x1, -1,"calloc failed");
    assertStreamReturn(threadData,0!=y1, -1,"calloc failed");

    if(do_data_recovery > 0){
        z0 = (double*)calloc(size_z,sizeof(double));
        z1 = (double*)calloc(size_z,sizeof(double));
        assertStreamReturn(threadData,0!=z0, -1,"calloc failed");
        assertStreamReturn(threadData,0!=z1, -1,"calloc failed");
    }

    functionODE_residual(data, threadData, x0, y0, z0);

    u = data->simulationInfo->inputVars;

    /* solverData->f1 must be set outside this function based on x */
    for(i = 0; i < size_u; i++) {
        usave = u[i];
        delta_hh = delta_h * (fabs(usave) + 1.0);
        u[i] += delta_hh;
        delta_hh = 1. / delta_hh;

        functionODE_residual(data, threadData, x1, y1, z1);

        for(j = 0; j < size_x; j++) {
            k = i * size_x + j;
            matrixB[k] = (x1[j] - x0[j]) * delta_hh;
        }
        for(j = 0; j < size_y; j++) {
            k = i * size_y + j;
            matrixD[k] = (y1[j] - y0[j]) * delta_hh;
        }
        if(do_data_recovery > 0){
            for(j = 0; j < size_z; j++) {
                k = i * size_z + j;
                matrixDz[k] = (z1[j] - z0[j]) * delta_hh;
            }
        }
        u[i] = usave;
    }

    free(x0);
    free(y0);
    free(x1);
    free(y1);
    if(do_data_recovery > 0){
        free(z0);
        free(z1);
    }

    return 0;
}


/*  Calculate the jacobian matrix by analytical finite difference */
int functionJacA(DATA* data, threadData_t *threadData, double* jac){

  const int index = data->callback->INDEX_JAC_A;
  JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[index]);
  unsigned int i,j,k;
  k = 0;
  if (jacobian->constColEqns) {
    jacobian->constColEqns(data, threadData, jacobian, NULL);
  }

  for(i=0; i < jacobian->sizeCols; i++)
  {
    jacobian->seedVars[i] = 1.0;
    if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
    {
      printf("Caluculate one col:\n");
      for(j=0;  j < jacobian->sizeCols;j++)
      {
        infoStreamPrint(OMC_LOG_JAC,0,"seed: jacobian->seedVars[%d]= %f",j,jacobian->seedVars[j]);
      }
    }

    data->callback->functionJacA_column(data, threadData, jacobian, NULL);

    for(j = 0; j < jacobian->sizeRows; j++)
    {
      jac[k++] = jacobian->resultVars[j];
      infoStreamPrint(OMC_LOG_JAC,0,"write in jac[%d]-[%d,%d]=%g from row[%d]=%g",k-1,i,j,jac[k-1],i,jacobian->resultVars[j]);
    }

    jacobian->seedVars[i] = 0.0;
  }
  if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
  {
    infoStreamPrint(OMC_LOG_JAC,0,"Print jac:");
    for(i=0;  i < jacobian->sizeRows;i++)
    {
      for(j=0;  j < jacobian->sizeCols;j++) {
        printf("% .5e ",jac[i+j*jacobian->sizeCols]);
      }
      printf("\n");
    }
  }

  return 0;
}
int functionJacB(DATA* data, threadData_t *threadData, double* jac){

  const int index = data->callback->INDEX_JAC_B;
  JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[index]);

  unsigned int i,j,k;
  k = 0;
  if (jacobian->constColEqns) {
    jacobian->constColEqns(data, threadData, jacobian, NULL);
  }

  for(i=0; i < jacobian->sizeCols; i++)
  {
    jacobian->seedVars[i] = 1.0;
    if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
    {
      printf("Caluculate one col:\n");
      for(j=0;  j < jacobian->sizeCols;j++)
      {
        infoStreamPrint(OMC_LOG_JAC,0,"seed: jacobian->seedVars[%d]= %f",j,jacobian->seedVars[j]);
      }
    }

    data->callback->functionJacB_column(data, threadData, jacobian, NULL);

    for(j = 0; j < jacobian->sizeRows; j++)
    {
      jac[k++] = jacobian->resultVars[j];
      infoStreamPrint(OMC_LOG_JAC,0,"write in jac[%d]-[%d,%d]=%g from row[%d]=%g",k-1,i,j,jac[k-1],i,jacobian->resultVars[j]);
    }

    jacobian->seedVars[i] = 0.0;
  }
  if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
  {
    infoStreamPrint(OMC_LOG_JAC, 0, "Print jac:");
    for(i=0;  i < jacobian->sizeRows;i++)
    {
      for(j=0;  j < jacobian->sizeCols;j++)
        printf("% .5e ",jac[i+j*jacobian->sizeCols]);
      printf("\n");
    }
  }

  return 0;
}
int functionJacC(DATA* data, threadData_t *threadData, double* jac){

  const int index = data->callback->INDEX_JAC_C;
  JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[index]);
  unsigned int i,j,k;
  k = 0;
  if (jacobian->constColEqns) {
    jacobian->constColEqns(data, threadData, jacobian, NULL);
  }

  for(i=0; i < jacobian->sizeCols; i++)
  {
    jacobian->seedVars[i] = 1.0;
    if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
    {
      printf("Caluculate one col:\n");
      for(j=0;  j < jacobian->sizeCols;j++)
        infoStreamPrint(OMC_LOG_JAC,0,"seed: jacobian->seedVars[%d]= %f",j,jacobian->seedVars[j]);
    }

    data->callback->functionJacC_column(data, threadData, jacobian, NULL);

    for(j = 0; j < jacobian->sizeRows; j++)
    {
      jac[k++] = jacobian->resultVars[j];
      infoStreamPrint(OMC_LOG_JAC,0,"write in jac[%d]-[%d,%d]=%g from row[%d]=%g",k-1,i,j,jac[k-1],i,jacobian->resultVars[j]);
    }

    jacobian->seedVars[i] = 0.0;
  }
  if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
  {
    infoStreamPrint(OMC_LOG_JAC, 0, "Print jac:");
    for(i=0;  i < jacobian->sizeRows;i++)
    {
      for(j=0;  j < jacobian->sizeCols;j++)
        printf("% .5e ",jac[i+j*jacobian->sizeCols]);
      printf("\n");
    }
  }

  return 0;
}
int functionJacD(DATA* data, threadData_t *threadData, double* jac){

  const int index = data->callback->INDEX_JAC_D;
  JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[index]);
  unsigned int i,j,k;
  k = 0;
  if (jacobian->constColEqns) {
    jacobian->constColEqns(data, threadData, jacobian, NULL);
  }

  for(i=0; i < jacobian->sizeCols; i++)
  {
    jacobian->seedVars[i] = 1.0;
    if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
    {
      printf("Caluculate one col:\n");
      for(j=0;  j < jacobian->sizeCols;j++) {
        infoStreamPrint(OMC_LOG_JAC,0,"seed: jacobian->seedVars[%d]= %f",j,jacobian->seedVars[j]);
      }
    }

    data->callback->functionJacD_column(data, threadData, jacobian, NULL);

    for(j = 0; j < jacobian->sizeRows; j++)
    {
      jac[k++] = jacobian->resultVars[j];
      infoStreamPrint(OMC_LOG_JAC,0, "write in jac[%d]-[%d,%d]=%g from row[%d]=%g",k-1,i,j,jac[k-1],i,jacobian->resultVars[j]);
    }

    jacobian->seedVars[i] = 0.0;
  }
  if(OMC_ACTIVE_STREAM(OMC_LOG_JAC))
  {
    infoStreamPrint(OMC_LOG_JAC, 0, "Print jac:");
    for(i=0;  i < jacobian->sizeRows;i++)
    {
      for(j=0;  j < jacobian->sizeCols;j++)
        printf("% .5e ",jac[i+j*jacobian->sizeCols]);
      printf("\n");
    }
  }

  return 0;
}



int linearize(DATA* data, threadData_t *threadData)
{
    /* Check if data recovery is requested */
    int do_data_recovery = omc_flag[FLAG_L_DATA_RECOVERY] ? 1 : 0;

    /* init linearization sizes */
    int size_A = data->modelData->nStates;
    int size_Inputs = data->modelData->nInputVars;
    int size_Outputs = data->modelData->nOutputVars;
    int size_z = data->modelData->nVariablesReal - 2*data->modelData->nStates;
    double* matrixA = (double*)calloc(size_A*size_A,sizeof(double));
    double* matrixB = (double*)calloc(size_A*size_Inputs,sizeof(double));
    double* matrixC = (double*)calloc(size_Outputs*size_A,sizeof(double));
    double* matrixD = (double*)calloc(size_Outputs*size_Inputs,sizeof(double));
    double* matrixCz = 0;
    double* matrixDz = 0;
    char *strA, *strB, *strC, *strD, *strCz = NULL, *strDz = NULL, *strX, *strU, *strZ0 = NULL;
    const char *filename, *ext = "", *frame = NULL;
    FILE *fout;
    const int isJulia = data->modelData->linearizationDumpLanguage == OMC_LINEARIZE_DUMP_LANGUAGE_JULIA;
    const int isPython = data->modelData->linearizationDumpLanguage == OMC_LINEARIZE_DUMP_LANGUAGE_PYTHON;
    const char *colSeparator = isJulia ? " " : ", ";
    const struct arrayFormat matrixFormat = {colSeparator, isPython ? "],\n\t[" : ";\n\t",
                                             isPython ? "[[" : "", isPython ? "]]\n" : "", isPython ? "[]\n" : ""};
    /* {} is not valid Modelica: zeros(0) creates an empty array */
    const struct arrayFormat vectorFormat = {colSeparator, "", isJulia || isPython ? "[" : "{", isJulia || isPython ? "]" : "}",
                                             isPython ? "[0]" : "zeros(0)"};
    const struct arrayFormat z0Format = {colSeparator, "", "{", "}", "zeros(0)"};

    assertStreamReturn(threadData,0!=matrixA, -1,"calloc failed");
    assertStreamReturn(threadData,0!=matrixB, -1,"calloc failed");
    assertStreamReturn(threadData,0!=matrixC, -1,"calloc failed");
    assertStreamReturn(threadData,0!=matrixD, -1,"calloc failed");

    if(do_data_recovery > 0){
        matrixCz = (double*)calloc(size_z*size_A,sizeof(double));
        matrixDz = (double*)calloc(size_z*size_Inputs,sizeof(double));
        assertStreamReturn(threadData,0!=matrixCz, -1,"calloc failed");
        assertStreamReturn(threadData,0!=matrixDz, -1,"calloc failed");
    }

    /* Need to do this before changing anything so that we get a proper z0 */
    if(do_data_recovery > 0){
        strZ0 = array2string(&data->localData[0]->realVars[2*size_A], 1, size_z, &z0Format);
    }

    /* Can currently only extract data recovery matrices Cz and Dz numerically, so we do this first if necessary */
    if(do_data_recovery > 0 || data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_A].evalColumn == NULL){
        /* Calculate numeric Jacobian */
        if(functionJacAC_num(data, threadData, matrixA, matrixC, matrixCz))
        {
            raiseStreamPrint(threadData, "Error, can not get Matrix A or C ");
            return 1;
        }
        if(functionJacBD_num(data, threadData, matrixB, matrixD, matrixDz))
        {
            raiseStreamPrint(threadData, "Error, can not get Matrix B or D ");
            return 1;
        }
    }

    /* Check if symbolic Jacobian available, if it is then use it (overwriting A,B,C,D if also doing data recovery) */
    if (data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_A].evalColumn != NULL){
        /* Retrieve symbolic Jacobian */
        /* Determine Matrix A */
        JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_A]);
        if(!data->callback->initialAnalyticJacobianA(data, threadData, jacobian)){
            assertStreamReturn(threadData,0==functionJacA(data, threadData, matrixA), -1,"Error, can not get Matrix A ");
        }

        /* Determine Matrix B */
        jacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_B]);
        if(!data->callback->initialAnalyticJacobianB(data, threadData, jacobian)){
            assertStreamReturn(threadData,0==functionJacB(data, threadData, matrixB), -1,"Error, can not get Matrix B ");
        }

        /* Determine Matrix C */
        jacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_C]);
        if(!data->callback->initialAnalyticJacobianC(data, threadData, jacobian)){
            assertStreamReturn(threadData,0==functionJacC(data, threadData, matrixC), -1,"Error, can not get Matrix C ");
        }

        /* Determine Matrix D */
        jacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_D]);
        if(!data->callback->initialAnalyticJacobianD(data, threadData, jacobian)){
            assertStreamReturn(threadData,0==functionJacD(data, threadData, matrixD), -1,"Error, can not get Matrix D ");
        }
    }

    strA = array2string(matrixA, size_A, size_A, &matrixFormat);
    strB = array2string(matrixB, size_A, size_Inputs, &matrixFormat);
    strC = array2string(matrixC, size_Outputs, size_A, &matrixFormat);
    strD = array2string(matrixD, size_Outputs, size_Inputs, &matrixFormat);
    if (do_data_recovery > 0)
    {
        strCz = array2string(matrixCz, size_z, size_A, &matrixFormat);
        strDz = array2string(matrixDz, size_z, size_Inputs, &matrixFormat);
    }
    strX = array2string(data->localData[0]->realVars, 1, size_A, &vectorFormat);
    strU = array2string(data->simulationInfo->inputVars, 1, size_Inputs, &vectorFormat);

    free(matrixA);
    free(matrixB);
    free(matrixC);
    free(matrixD);
    if(do_data_recovery > 0){
        free(matrixCz);
        free(matrixDz);
    }
    switch(data->modelData->linearizationDumpLanguage){
      case OMC_LINEARIZE_DUMP_LANGUAGE_MODELICA:  ext = ".mo";  break;
      case OMC_LINEARIZE_DUMP_LANGUAGE_MATLAB:    ext = ".m";   break;
      case OMC_LINEARIZE_DUMP_LANGUAGE_JULIA:     ext = ".jl";  break;
      case OMC_LINEARIZE_DUMP_LANGUAGE_PYTHON:    ext = ".py";  break;
    }
    /* ticket #5927: Don't use the model name to prevent bad names for certain languages. */
    if (omc_flag[FLAG_OUTPUT_PATH]) {
      GC_asprintf(&filename, "%s/linearized_model%s", omc_flagValue[FLAG_OUTPUT_PATH], ext);
    } else {
      GC_asprintf(&filename, "linearized_model%s", ext);
    }

    fout = omc_fopen(filename,"wb");
    if(fout){
        if(do_data_recovery > 0){
            frame = data->callback->linear_model_datarecovery_frame();
            fprintf(fout, frame, strX, strU, strZ0, strA, strB, strC, strD, strCz, strDz);
        }else{
            frame = data->callback->linear_model_frame();
            fprintf(fout, frame, strX, strU, strA, strB, strC, strD, (double) data->simulationInfo->stopTime);
        }
        fclose(fout);
    }
    free(strA);
    free(strB);
    free(strC);
    free(strD);
    free(strCz);
    free(strDz);
    free(strX);
    free(strU);
    free(strZ0);
    if(!fout){
        raiseStreamPrint(threadData, "Cannot open File %s", filename);
        omc_rc_release((void*) filename);
        return -1;
    }

    if (0 == strcmp(frame, "")) {
        errorStreamPrint(OMC_LOG_STDOUT, 0, "Linear model could not be created.");
    } else {
        if (data->modelData->runTestsuite) {
            infoStreamPrint(OMC_LOG_STDOUT, 0, "Linear model is created.");
        }
        else {
          if (omc_flag[FLAG_OUTPUT_PATH]) {
            infoStreamPrint(OMC_LOG_STDOUT, 0, "Linear model is created at %s", filename);
          } else {
            char* cwd = getcwd(NULL, 0); /* call with NULL and 0 to allocate the buffer dynamically (no pathmax needed) */
            if(!cwd) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "Linear model %s is created, but getting the full path failed.", filename);
            }
            else {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "Linear model is created at %s/%s", cwd, filename);
              free(cwd);
            }
          }
          infoStreamPrint(OMC_LOG_STDOUT, 0, "The output format can be changed with the command line option --linearizationDumpLanguage.");
          infoStreamPrint(OMC_LOG_STDOUT, 0, "The options are: --linearizationDumpLanguage=none, modelica, matlab, julia, python.");
          infoStreamPrint(OMC_LOG_STDOUT, 0, "In OMEdit Simulation Setup->Linearize->Target language for linearized model.");
        }
      }
    omc_rc_release((void*) filename);
    return 0;
}

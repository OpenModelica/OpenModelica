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

 This file contains interfacing functions. Theses are the
 actual functions that are available for calling by the
 code generated from Modelica source.
 If a function is not called from the generated code please
 don not add it here.
 If the feature involves complex operations then define it
 somewhere else and and just create interface for it here
 (If it needs to be exported.)

 See the header file for more comments.

 Mahder.Gebremedhin@liu.se  2012-03-31

*/



#include "omc_ocl_interface.h"


size_t modelica_array_nr_of_elements(base_array_t *a){
    int i;
    size_t nr_of_elements = 1;
    for (i = 0; i < a->ndims; ++i) {
        nr_of_elements *= a->dim_size[i];
    }
    return nr_of_elements;
}

size_t device_array_nr_of_elements(device_array *a){
    int i;
    size_t nr_of_elements = 1;
    for (i = 0; i < a->ndims; ++i) {
        nr_of_elements *= a->dim_size[i];
    }
    return nr_of_elements;
}


static inline modelica_real *real_ptrget(real_array *a, size_t i){
    return ((modelica_real *) a->data) + i;
}

static inline modelica_integer *integer_ptrget(integer_array *a, size_t i){
    return ((modelica_integer *) a->data) + i;
}


int array_shape_eq(const base_array_t *a, const device_array *b)
{
    int i;

    if(a->ndims != b->ndims) {
        fprintf(stderr, "a->ndims != b->ndims, %d != %d\n", a->ndims, b->ndims);
        return 0;
    }

    for(i = 0; i < a->ndims; ++i) {
        if(a->dim_size[i] != b->dim_size[i]) {
            fprintf(stderr, "a->dim_size[%d] != b->dim_size[%d], %d != %d\n",
                    i, i, (int) a->dim_size[i], (int) b->dim_size[i]);
            return 0;
        }
    }

    return 1;
}

int array_shape_eq(const device_array *a, const device_array *b)
{
    int i;

    if(a->ndims != b->ndims) {
        fprintf(stderr, "a->ndims != b->ndims, %d != %d\n", a->ndims, b->ndims);
        return 0;
    }

    for(i = 0; i < a->ndims; ++i) {
        if(a->dim_size[i] != b->dim_size[i]) {
            fprintf(stderr, "a->dim_size[%d] != b->dim_size[%d], %d != %d\n",
                    i, i, (int) a->dim_size[i], (int) b->dim_size[i]);
            return 0;
        }
    }

    return 1;
}


/* One based index*/
size_t ocl_calc_base_index_va(base_array_t *source, int ndims, va_list ap){
    int i;
    size_t index;
    int dim_i;

    index = 0;
    for (i = 0; i < ndims; ++i) {
        dim_i = va_arg(ap, modelica_integer) - 1;
        index = index * source->dim_size[i] + dim_i;
    }

    return index;
}




static void device_array_set_dims(device_array *dest, int ndims, const _index_t *dims){
    int i;
    dest->ndims = ndims;
    dest->dim_size = size_alloc(ndims);
    for (i = 0; i < ndims; ++i) {
        dest->dim_size[i] = dims[i];
    }
}

void omc_device_array_alloc_dims(device_array *dest, int ndims, const _index_t *dims, size_t sze){
    int i;
    modelica_integer *info = (modelica_integer*) malloc((ndims + 1) * sizeof(modelica_integer));

    device_array_set_dims(dest, ndims, dims);
    dest->data = ocl_device_alloc(device_array_nr_of_elements(dest) * sze);
    info[0] = ndims;
    for (i = 0; i < ndims; ++i) {
        info[i + 1] = dims[i];
    }
    dest->info_dev = ocl_device_alloc_init(info, (ndims + 1) * sizeof(modelica_integer));
    free(info);
}

void omc_device_local_array_alloc_dims(device_array *dest, int ndims, const _index_t *dims){
    device_array_set_dims(dest, ndims, dims);
    dest->data = NULL;
    dest->info_dev = NULL;
}


void free_device_array(device_array* dest){
    cl_int err;
    err = clReleaseMemObject(dest->data);
    ocl_error_check(OCL_REALEASE_MEM_OBJECT, err);
    err = clReleaseMemObject(dest->info_dev);
    ocl_error_check(OCL_REALEASE_MEM_OBJECT, err);
    omc_rc_release(dest->dim_size);
}

// This is just overloaded to allow the device arrays
// be freed properly.
void free_device_array(base_array_t* dest){
}




void simple_array_copy_data(device_array dev_array, base_array_t* host_array_ptr, size_t elem_sze){
    assert(array_shape_eq(host_array_ptr, &dev_array));
    int nr_of_elm = device_array_nr_of_elements(&dev_array);
    ocl_copy_back_to_host(dev_array.data, host_array_ptr->data, elem_sze, nr_of_elm);
}

void simple_array_copy_data(base_array_t host_array, device_array* dev_array_ptr, size_t elem_sze){
    assert(array_shape_eq(&host_array, dev_array_ptr));
    int nr_of_elm = modelica_array_nr_of_elements(&host_array);
    ocl_copy_to_device(dev_array_ptr->data, host_array.data, elem_sze, nr_of_elm);
}

void simple_array_copy_data(device_array dev_array1, device_array* dev_array_ptr2, size_t elem_sze){
    assert(array_shape_eq(&dev_array1, dev_array_ptr2));
    int nr_of_elm = device_array_nr_of_elements(&dev_array1);
    ocl_copy_device_to_device(dev_array1.data, dev_array_ptr2->data, elem_sze, nr_of_elm);
}



// //functions used for copying scalars. Scalars in the normal(serial C) code generation
// //of modelica are copied by assignment (a = b). However to be able to copy them b'n
// //GPU and host CPU we need to change the assignments to copy functions.
// void copy_assignment_helper_integer(modelica_integer* v1, modelica_integer* v2){
    // *v1 = *v2;
// }

// void copy_assignment_helper_integer(device_integer* v1, modelica_integer* v2){
    // ocl_copy_to_device_integer(*v1, (modelica_integer* )v2, 1);
// }

// void copy_assignment_helper_integer(modelica_integer* v1, device_integer* v2){
    // ocl_copy_back_to_host_integer(*v2, (modelica_integer* )v1, 1);
// }

// void copy_assignment_helper_integer(device_integer* v1, device_integer* v2){
    // ocl_copy_device_to_device_integer(*v2, *v1, 1);
// }

// void copy_assignment_helper_real(modelica_real* v1, modelica_real* v2){
    // *v1 = *v2;
// }

// void copy_assignment_helper_real(device_real* v1, modelica_real* v2){
    // ocl_copy_to_device_real(*v1, (modelica_real* )v2, 1);
// }

// void copy_assignment_helper_real(modelica_real* v1, device_real* v2){
    // ocl_copy_back_to_host_real(*v2, (modelica_real* )v1, 1);
// }

// void copy_assignment_helper_real(device_real* v1, device_real* v2){
    // ocl_copy_device_to_device_real(*v2, *v1, 1);
// }



//this function is added to solve a problem with a memory leak when returning arrays
//from functions. Arrays used to be assigned just like normal scalar variables. Which causes the
//allocated memory on the lhs to be lost when the pointer is replaced with the new one.
//this fixes the problem for parallel arrays. for serial arrays the memory is restored when the
//function returns(not dynamic allocation), So the only lose in serial case is visible just until
//the function returns.
void swap_and_release(device_array* lhs, device_array* rhs){
    clReleaseMemObject(lhs->data);
    clReleaseMemObject(lhs->info_dev);
    omc_rc_release(lhs->dim_size);
    *lhs = *rhs;
}

//simple assignment works fine for serial arrays.
void swap_and_release(base_array_t* lhs, base_array_t* rhs){
    *lhs = *rhs;
}


//functions following here are just the same function(the one in real/integer_array.c/h) declared with different names
//this is done to be able to use the same generated code in normal c runtime and as well as in OpenCL kernels
//which, right now, doesn't support overloading or the stdarg standard library.
//even though the functions have the same body here they will have different body on the OpenCL counterparts

modelica_real* real_array_element_addr_c99_1(real_array* source,int ndims,...){
    va_list ap;
    modelica_real* tmp;

    va_start(ap,ndims);
    tmp = real_ptrget(source, ocl_calc_base_index_va(source, ndims, ap));
    va_end(ap);

    return tmp;
}

modelica_real* real_array_element_addr_c99_2(real_array* source,int ndims,...){
    va_list ap;
    modelica_real* tmp;

    va_start(ap,ndims);
    tmp = real_ptrget(source, ocl_calc_base_index_va(source, ndims, ap));
    va_end(ap);

    return tmp;
}

modelica_real* real_array_element_addr_c99_3(real_array* source,int ndims,...){
    va_list ap;
    modelica_real* tmp;

    va_start(ap,ndims);
    tmp = real_ptrget(source, ocl_calc_base_index_va(source, ndims, ap));
    va_end(ap);

    return tmp;
}

modelica_integer* integer_array_element_addr_c99_1(integer_array* source,int ndims,...){
    va_list ap;
    modelica_integer* tmp;

    va_start(ap,ndims);
    tmp = integer_ptrget(source, ocl_calc_base_index_va(source, ndims, ap));
    va_end(ap);

    return tmp;
}

modelica_integer* integer_array_element_addr_c99_2(integer_array* source,int ndims,...){
    va_list ap;
    modelica_integer* tmp;

    va_start(ap,ndims);
    tmp = integer_ptrget(source, ocl_calc_base_index_va(source, ndims, ap));
    va_end(ap);

    return tmp;
}

modelica_integer* integer_array_element_addr_c99_3(integer_array* source,int ndims,...){
    va_list ap;
    modelica_integer* tmp;

    va_start(ap,ndims);
    tmp = integer_ptrget(source, ocl_calc_base_index_va(source, ndims, ap));
    va_end(ap);

    return tmp;
}


//array dimension size functions.
modelica_integer size_of_dimension_real_array(device_real_array dev_arr, modelica_integer dim){
    return dev_arr.dim_size[dim - 1];
}

//array dimension size functions.
modelica_integer size_of_dimension_integer_array(device_integer_array dev_arr, modelica_integer dim){
    return dev_arr.dim_size[dim - 1];
}


/*
void print_array_info(device_real_array* arr){

    printf("nr of dims = %ld \n", arr->info[0]);

    for (int i = 1; i <= arr->info[0]; i++){
        printf("size of dim %d = %ld \n", i,arr->info[i]);
    }
    printf("array data pts to %d\n", arr->data);
}
*/

void print_array(real_array* arr){
  printf("\n\n");
  for(int q = 1; q < arr->dim_size[0]; q++){
    printf(" | %f", (*real_array_element_addr_c99_1(arr, 1, ((modelica_integer) q))));
  }
  printf("\n\n\n");
}

/*
void print_array(device_real_array* dev_arr){
  real_array arr;
  int nr_of_elm = device_array_nr_of_elements(dev_arr);
  alloc_real_array(&arr, 1, nr_of_elm);
  copy_real_array_data(dev_arr, &arr);
  print_array(&arr);
}
*/

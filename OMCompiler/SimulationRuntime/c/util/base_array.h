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

#ifndef BASE_ARRAY_H_
#define BASE_ARRAY_H_

#include "../openmodelica.h"
#include <stdlib.h>
#include <stdarg.h>
#include "omc_msvc.h"

_index_t getIndex_2D(_index_t *dim, int i, int j);
_index_t getIndex_3D(_index_t *dim, int i, int j, int k);
_index_t getIndex_4D(_index_t *dim, int i, int j, int k, int l);
_index_t getIndex_5D(_index_t *dim, int i, int j, int k, int l, int m);

/* Settings the fields of a base_array */
void base_array_create(base_array_t *dest, void *data, int ndims, va_list ap);

/* Allocation of a vector */
void simple_alloc_1d_base_array(base_array_t *dest, int n, void *data);

/* Allocation of a matrix */
void simple_alloc_2d_base_array(base_array_t *dest, int r, int c, void *data);

/* Allocate array */
size_t alloc_base_array(base_array_t *dest, int ndims, va_list ap);

/* An owned array of elements of sze bytes, with its sizes in the same block
   as the elements. */
void omc_array_alloc_dims(base_array_t *dest, int ndims, const _index_t *dims, size_t sze);
void omc_array_alloc_1d(base_array_t *dest, _index_t n, size_t sze);
void omc_array_alloc_2d(base_array_t *dest, _index_t r, _index_t c, size_t sze);
/* The shape of source. */
void omc_array_alloc_like(base_array_t *dest, const base_array_t *source, size_t sze);
/* The shape of source, with size_k as the size of dimension k (1-based). */
void omc_array_alloc_cat(base_array_t *dest, const base_array_t *source, int k, _index_t size_k, size_t sze);
/* ndims sizes from ap; returns the number of elements. */
size_t omc_array_alloc_va(base_array_t *dest, int ndims, size_t sze, va_list ap);

/* Allocates dest with the shape of source[spec]. */
void omc_array_index_alloc(const base_array_t *source, const index_spec_t *spec, base_array_t *dest, size_t sze);
int omc_array_slice_range(const base_array_t *source, _index_t start, _index_t stop, base_array_t *dest, size_t sze);

/* Up to 8 indices in buf, else a counted block. The immortal count of buf
   makes omc_rc_release_inline a no-op on it. */
typedef struct { mmc_uint_t rc; _index_t d[8]; } omc_index_buf_t;
_index_t* omc_index_alloc(omc_index_buf_t *buf, int n);

/* Number of elements in array. */
_index_t base_array_nr_of_elements(const base_array_t a);

/* Writes element `i` of `data` into `buffer`, returns like snprintf. */
typedef int (*base_array_format_element_t)(char *buffer, size_t bufsize, const void *data, _index_t i);

/* Write vector into null-terminated string, e.g. "{1, 2, 3}". */
void base_vector_to_string(const base_array_t *source, modelica_boolean isScalar,
                           base_array_format_element_t format_element,
                           char *buffer, size_t bufsize);


/* Clones fields */
void clone_base_array_spec(const base_array_t *source, base_array_t *dest);

void clone_reverse_base_array_spec(const base_array_t* source, base_array_t* dest);

int ndims_base_array(const base_array_t* a);

/* size of the ith dimension of an array */
_index_t size_of_dimension_base_array(const base_array_t a, int i);

/* Helper functions */
int base_array_ok(const base_array_t *a);
int check_base_array_dim_sizes(const base_array_t *elts, int n);
void check_base_array_same_size(threadData_t *threadData, const base_array_t a, const base_array_t b, const char *exp);
int base_array_shape_eq(const base_array_t *a, const base_array_t *b);
int base_array_one_element_ok(const base_array_t *a);
/* The error of scalar(a) if base_array_one_element_ok(a) is false. */
void raise_not_scalar_array(const base_array_t *a);

size_t calc_base_index_spec(int ndims, const _index_t* idx_vec,
                            const base_array_t *arr, const index_spec_t *spec);
size_t calc_base_index(int ndims, const _index_t *idx_vec, const base_array_t *arr);
size_t calc_base_index_va(const base_array_t *source, int ndims, va_list ap);

/* Reports an out-of-bounds subscript and exits. Returns size_t so that the
 * omc_array_index* macros can use it as the failing arm of a conditional. */
size_t omc_array_bounds_error(int dim, _index_t dim_size, _index_t sub);

size_t calc_base_index_dims_subs(int ndims,...);

int index_spec_fit_base_array(const index_spec_t *s, const base_array_t *a);
_index_t index_spec_nr_of_elements(const index_spec_t *s, const base_array_t *a);

/* Helper function for indexed_assign_TYPE_array; allocates the ndims and dim_size */
void indexed_assign_base_array_size_alloc(const base_array_t *source, base_array_t *dest, const index_spec_t *dest_spec, _index_t** _idx_vec1, _index_t** _idx_size);

/* <type>_array_create without the variable arguments: dest borrows data and
   gets a copy of the ndims sizes in dims. */
void omc_array_wrap(base_array_t *dest, void *data, int ndims, const _index_t *dims);

/* vector(src) of an array of scalars of sze bytes; exp is the expression. */
void omc_array_vector(threadData_t *threadData, const base_array_t *src, base_array_t *dest, size_t sze, const char *exp);
/* dest gets n stacked arrays of the shape of elts[0], not filled; returns 0
   after an error if the shapes of elts differ. */
int omc_array_alloc_stacked(base_array_t *dest, int n, const base_array_t *elts, size_t sze);
/* array_alloc_<type>_array for the n arrays in elts, whose elements have sze
   bytes: the array of them, without the variable arguments. */
void omc_array_alloc_arrays(base_array_t *dest, int n, const base_array_t *elts, size_t sze);
/* cat_alloc_<t>_array of the n arrays at elts, for elements of sze bytes
   that are not reference counted. */
void omc_array_cat_alloc(int k, base_array_t *dest, int n, const base_array_t *elts, size_t sze);
/* 1 if a * b is a matrix product of fitting sizes, else 0 after an error. */
int omc_matrix_product_fits(const base_array_t *a, const base_array_t *b);
/* cat(k, ...) into dest, which has the size of the result. */
void omc_array_cat(int k, base_array_t *dest, int n, const base_array_t *elts, size_t sze);
/* The size of dimension k of cat(k, ...), or -1 after an error if the
   arrays do not fit. */
_index_t omc_array_cat_size(int k, int n, const base_array_t *elts);
/* 1 if the arrays fit cat(k, ...) and dest has the size of the result,
   else 0 after an error. */
int omc_array_cat_fits(int k, const base_array_t *dest, int n, const base_array_t *elts);
void omc_matrix_alloc(threadData_t *threadData, const base_array_t *a, size_t sze, base_array_t *dest);
_index_t omc_array_size_p(const base_array_t *a, int i);
_index_t omc_array_nr_of_elements_p(const base_array_t *a);

/* Take a reference to what this array holds, so that a second base_array_t (a
   copy of the struct, or an output handed to a caller) can own it too. */
void omc_array_retain(base_array_t *a);

/* Drop this array's references. `data` goes only if the array owns it (see
   base_array_s.owns_data); `dim_size` always belongs to the array. Safe on a
   zeroed array, which is how generated code declares its locals. */
void omc_array_release(base_array_t *a);

/* As omc_array_release, but the elements are records that own their members.
   `release` is the record's generated <R>_release_p. */
void omc_record_array_release(base_array_t *a, void (*release)(void*), size_t elem_size);

/* As omc_array_release, but the elements are modelica_string handles. They
   belong to the element buffer rather than to this wrapper, so they are
   released only when this is the last reference to that buffer -- promote_*
   hands the same buffer to a second array. */
void omc_string_array_release(base_array_t *a);

/* See omc_string_disown: the caller owns an array handed out, so the release at
   _return: must not find it here. */
static inline void omc_array_disown(base_array_t *a)
{
    a->data = NULL;
    a->dim_size = NULL;
    a->owns_data = 0;
}

#endif /* BASE_ARRAY_H_ */

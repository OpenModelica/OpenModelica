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


#include "base_array.h"
#include "index_spec.h"
#include "../gc/omc_gc.h"
#include "omc_string.h"
#include "omc_error.h"

#include <stdlib.h>
#include <stdio.h>
#include <stdarg.h>
#include <string.h>


/**
 * @brief Calculate flat index for 2D array element access.
 *
 * Converts 2D subscripts (i, j) to a flat 1D index using row-major order.
 *
 * @param dim  Pointer to dimension sizes array (at least 2 elements).
 * @param i    Row index (0-based).
 * @param j    Column index (0-based).
 *
 * @return Flat 1D index for row-major storage.
 *
 * @note Uses row-major (C-style) array layout: index = i * dim[1] + j
 */
_index_t getIndex_2D(_index_t * dim, int i, int j) {
  return i * dim[1] + j;
}

/**
 * @brief Calculate flat index for 3D array element access.
 *
 * Converts 3D subscripts (i, j, k) to a flat 1D index using row-major order.
 *
 * @param dim  Pointer to dimension sizes array (at least 3 elements).
 * @param i    First dimension index (0-based).
 * @param j    Second dimension index (0-based).
 * @param k    Third dimension index (0-based).
 *
 * @return Flat 1D index for row-major storage.
 *
 * @note Uses row-major array layout: index = (i * dim[1] + j) * dim[2] + k
 */
_index_t getIndex_3D(_index_t * dim, int i, int j, int k) {
  return (i * dim[1] + j) * dim[2] + k;
}

/**
 * @brief Calculate flat index for 4D array element access.
 *
 * Converts 4D subscripts (i, j, k, l) to a flat 1D index using row-major order.
 *
 * @param dim  Pointer to dimension sizes array (at least 4 elements).
 * @param i    First dimension index (0-based).
 * @param j    Second dimension index (0-based).
 * @param k    Third dimension index (0-based).
 * @param l    Fourth dimension index (0-based).
 *
 * @return Flat 1D index for row-major storage.
 */
_index_t getIndex_4D(_index_t * dim, int i, int j, int k, int l) {
  return ((i * dim[1] + j) * dim[2] + k) * dim[3] + l;
}

/**
 * @brief Calculate flat index for 5D array element access.
 *
 * Converts 5D subscripts (i, j, k, l, m) to a flat 1D index using row-major
 * order.
 *
 * @param dim  Pointer to dimension sizes array (at least 5 elements).
 * @param i    First dimension index (0-based).
 * @param j    Second dimension index (0-based).
 * @param k    Third dimension index (0-based).
 * @param l    Fourth dimension index (0-based).
 * @param m    Fifth dimension index (0-based).
 *
 * @return Flat 1D index for row-major storage.
 */
_index_t getIndex_5D(_index_t * dim, int i, int j, int k, int l, int m) {
  return (((i * dim[1] + j) * dim[2] + k) * dim[3] + l) * dim[4] + m;
}

/**
 * @brief Calculate total number of elements in an array.
 *
 * Computes the product of all dimension sizes to get the total element count.
 *
 * @param a  The base array structure.
 *
 * @return Total number of elements in the array.
 */
_index_t omc_array_nr_of_elements_p(const base_array_t *a)
{
  int i;
  _index_t nr_of_elements = 1;
  for(i = 0; i < a->ndims; ++i) {
     nr_of_elements *= a->dim_size[i];
  }
  return nr_of_elements;
}

_index_t base_array_nr_of_elements(const base_array_t a)
{
  return omc_array_nr_of_elements_p(&a);
}

/**
 * @brief Get the size of a specific dimension in an array.
 *
 * Returns the size of the i-th dimension (1-based indexing).
 *
 * @param a  The base array structure.
 * @param i  Dimension index (1-based: 1 to ndims).
 *
 * @return Size of the specified dimension, or 0 if dimension index is out of bounds
 *         or any prior dimension has size 0.
 *
 * @attention Uses 1-based indexing for dimensions (Modelica convention).
 */
_index_t omc_array_size_p(const base_array_t *a, int i)
{
  int j;

  if ((i > 0) && (i <= a->ndims)) {
    return a->dim_size[i-1];
  }
  /* This is a weird work-around to return 0 if the dimension is out of bounds and a dimension is 0
   * The reason is that we lose the dimensions in the DAE.ARRAY after a 0-dimension
   * Note: We return size(arr,2)=0 if arr has dimensions [0,2], and not the expected 2
   */
  for (j=0; j<a->ndims; j++) {
    if (a->dim_size[j] == 0) {
      return 0;
    }
  }
  omc_assert(NULL, omc_dummyFileInfo, "size_of_dimension_base_array failed for i=%d, ndims=%d (ndims out of bounds)", i, a->ndims);
  return 0;
}

_index_t size_of_dimension_base_array(const base_array_t a, int i)
{
  return omc_array_size_p(&a, i);
}

/**
 * @brief Initialize a base array structure with existing data and dimension information.
 *
 * Sets all fields in a base_array structure: data pointer, number of dimensions
 * (ndims), and dimension sizes. The dimension sizes are extracted from a variable
 * argument list passed as a va_list.
 *
 * @param dest   Pointer to the base_array structure to initialize.
 * @param data   Pointer to the pre-allocated data buffer for array elements.
 * @param ndims  Number of dimensions.
 * @param ap     Variable argument list containing ndims dimension size values
 *               (each of type _index_t).
 *
 * @pre data pointer should be valid (typically allocated via malloc or gc).
 * @pre ap must contain exactly ndims dimension size arguments of type _index_t.
 *
 * @note This is the low-level initialization function. Type-specific wrappers
 *       like real_array_create() typically call this function internally.
 *
 * @attention Sets dest->flexible to 0. The caller is responsible for ensuring
 *            the data buffer is large enough to hold all array elements.
 */
void base_array_create(base_array_t *dest, void *data, int ndims, va_list ap)
{
    int i;

    dest->data = data;
    dest->ndims = ndims;

    dest->dim_size = size_alloc(ndims);

    for(i = 0; i < ndims; ++i) {
        dest->dim_size[i] = va_arg(ap, _index_t);
    }

    dest->flexible = 0;
    dest->owns_data = 0;
}

/**
 * @brief Validate that a base_array structure is well-formed.
 *
 * Performs comprehensive validity checks on all fields of the base_array structure.
 *
 * @param a  Pointer to the base_array to validate.
 *
 * @return 1 if array is valid, 0 otherwise. Prints error messages to stderr for each
 *         validation failure.
 *
 * @attention This function performs diagnostic output to stderr. Failures indicate
 *            critical structural problems with the array.
 */
int base_array_ok(const base_array_t *a)
{
    int i;
    if(a == NULL) {
      fprintf(stderr, "base_array.c: array is NULL!\n"); fflush(stderr);
      return 0;
    }
    if(a->ndims < 0) {
      fprintf(stderr, "base_array.c: the number of array dimensions are < 0!\n"); fflush(stderr);
      return 0;
    }
    if(a->dim_size == NULL) {
      fprintf(stderr, "base_array.c: array dimensions sizes are NULL!\n"); fflush(stderr);
      return 0;
    }
    for(i = 0; i < a->ndims; ++i) {
        if(a->dim_size[i] < 0) {
          fprintf(stderr, "base_array.c: array dimension size for dimension %d is %d < 0!\n", i, (int) a->dim_size[i]); fflush(stderr);
          return 0;
        }
    }
    return 1;
}

/**
 * @brief Verify that multiple arrays have identical dimensions.
 *
 * Helper function for operations like concatenation. Asserts that all provided
 * arrays have the same number of dimensions and matching dimension sizes.
 *
 * @param elts  Array of base_array pointers to check.
 * @param n     Number of arrays in the elts array.
 *
 * @return 1 if they have, else 0 after an error.
 *
 * @pre All pointers in elts must be valid and non-NULL.
 *
 * @attention Used internally by array allocation and concatenation functions.
 */
int check_base_array_dim_sizes(const base_array_t *elts, int n)
{
    int i, curdim;
    int ndims = elts[0].ndims;
    for(i = 1; i < n; ++i) {
        if (elts[i].ndims != ndims) {
            omc_assert(NULL, omc_dummyFileInfo, "The arrays of an array constructor have different numbers of dimensions: %d and %d.", ndims, elts[i].ndims);
            return 0;
        }
    }
    for(curdim = 0; curdim < ndims; ++curdim) {
        int dimsize = elts[0].dim_size[curdim];
        for(i = 1; i < n; ++i) {
            if (elts[i].dim_size[curdim] != dimsize) {
                omc_assert(NULL, omc_dummyFileInfo, "Dimension %d of the arrays of an array constructor has different sizes: %d and %d.", curdim + 1, dimsize, (int) elts[i].dim_size[curdim]);
                return 0;
            }
        }
    }
    return 1;
}

/**
 * @brief Stop with an error if two arrays do not have the same size.
 *
 * The code generators call this before an element-wise operation when a
 * dimension of an operand is not known at compile time.
 *
 * @param exp  The operation, for the error message.
 */
void check_base_array_same_size(threadData_t *threadData, const base_array_t a, const base_array_t b, const char *exp)
{
    int i;

    if (a.ndims != b.ndims) {
        omc_assert(threadData, omc_dummyFileInfo, "The operands of %s have different numbers of dimensions: %d and %d.", exp, a.ndims, b.ndims);
    }

    for (i = 0; i < a.ndims; ++i) {
        if (a.dim_size[i] != b.dim_size[i]) {
            omc_assert(threadData, omc_dummyFileInfo, "Dimension %d of %s has different sizes: %ld and %ld.", i + 1, exp, (long) a.dim_size[i], (long) b.dim_size[i]);
        }
    }
}

/**
 * @brief Compare the shapes (dimensions) of two arrays for equality.
 *
 * Checks if two arrays have the same number of dimensions and all matching
 * dimension sizes.
 *
 * @param a  First array to compare.
 * @param b  Second array to compare.
 *
 * @return 1 if arrays have identical shapes, 0 otherwise. Prints diagnostic
 *         messages to stderr if shapes differ.
 */
int base_array_shape_eq(const base_array_t *a, const base_array_t *b)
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

/**
 * @brief Check if an array contains exactly one element.
 *
 * Verifies that all dimensions have size 1, indicating a single-element array
 * (equivalent to a scalar in array form).
 *
 * @param a  The array to check.
 *
 * @return 1 if array has exactly one element (all dims = 1), 0 otherwise.
 */
int base_array_one_element_ok(const base_array_t *a)
{
    int i;

    for(i = 0; i < a->ndims; ++i) {
        if(a->dim_size[i] != 1) {
            return 0;
        }
    }
    return 1;
}

void raise_not_scalar_array(const base_array_t *a)
{
    raiseStreamPrint(NULL, "scalar() needs an array with exactly one element, but the array has %lu elements.",
                     (unsigned long) base_array_nr_of_elements(*a));
}

/**
 * @brief Validate that an index specification fits a base array.
 *
 * Checks that an index_spec_t structure is compatible with a base_array structure,
 * verifying that dimensions agree and all indices are within valid bounds.
 *
 * @param s  Index specification to validate.
 * @param a  Base array to validate against.
 *
 * @return 1 if index spec fits the array, 0 otherwise. Prints diagnostic error
 *         messages to stderr if validation fails.
 *
 * @attention Used to validate array indexing operations before execution.
 */
int index_spec_fit_base_array(const index_spec_t *s, const base_array_t *a)
{
    int i, j;

    if(s->ndims != a->ndims) {
        fprintf(stderr, "index spec dimensions and array dimensions do not agree %d != %d\n",
                (int)s->ndims, (int)a->ndims); fflush(stderr);
        return 0;
    }
    for(i = 0; i < s->ndims; ++i) {
        if(s->index_type[i] == 'S') {
            if (s->index[i] != NULL)
            {
              if((s->index[i][0] < 0) || (s->index[i][0] > a->dim_size[i])) {
                  fprintf(stderr,
                          "scalar s->index[%d][0] == %d incorrect, a->dim_size[%d] == %d\n",
                          i, (int) s->index[i][0], i, (int) a->dim_size[i]); fflush(stderr);
                  return 0;
              }
            }
        }

        if(s->index[i] != NULL)
        {
            for(j = 0; j < s->dim_size[i]; ++j) {
                if((s->index[i][j] <= 0) || (s->index[i][j] > a->dim_size[i])) {
                    fprintf(stderr,
                            "array s->index[%d][%d] == %d incorrect, a->dim_size[%d] == %d\n",
                            i, j, (int) s->index[i][j], i, (int) a->dim_size[i]); fflush(stderr);
                    return 0;
                }
            }
        }
    }

    return 1;
}

/**
 * @brief Number of elements an index specification selects.
 *
 * @param s  Index specification, fitting a.
 * @param a  Array that s indexes.
 * @return   The product of the sizes of the dimensions s keeps.
 */
_index_t index_spec_nr_of_elements(const index_spec_t *s, const base_array_t *a)
{
    int i;
    _index_t n = 1;

    for(i = 0; i < s->ndims; ++i) {
        switch(s->index_type[i]) {
        case 'W': n *= a->dim_size[i]; break;
        case 'A': n *= s->dim_size[i]; break;
        default: break;
        }
    }
    return n;
}

/**
 * @brief Initialize a 1D base array with existing data.
 *
 * Convenience function for creating a simple 1D array structure with pre-allocated data.
 *
 * @param dest  Pointer to the base_array structure to initialize.
 * @param n     Size of the 1D array (number of elements).
 * @param data  Pointer to the pre-allocated data buffer.
 */
void simple_alloc_1d_base_array(base_array_t *dest, int n, void *data)
{
    dest->ndims = 1;
    dest->dim_size = size_alloc(1);
    dest->dim_size[0] = n;
    dest->data = data;
    dest->flexible = 0;
    dest->owns_data = 1;
}

/**
 * @brief Initialize a 2D base array with existing data.
 *
 * Convenience function for creating a simple 2D array structure with pre-allocated data.
 *
 * @param dest  Pointer to the base_array structure to initialize.
 * @param r     Number of rows.
 * @param c     Number of columns.
 * @param data  Pointer to the pre-allocated data buffer.
 */
void simple_alloc_2d_base_array(base_array_t *dest, int r, int c, void *data)
{
    dest->ndims = 2;
    dest->dim_size = size_alloc(2);
    dest->dim_size[0] = r;
    dest->dim_size[1] = c;
    dest->data = data;
    dest->flexible = 0;
    dest->owns_data = 1;
}

/**
 * @brief Allocate and initialize a base array structure with variable dimensions.
 *
 * Initializes a base_array structure by setting the number of dimensions and
 * allocating space for dimension sizes. The dimension sizes are extracted from
 * a variable argument list. Computes the total number of elements needed.
 *
 * @param dest   Pointer to the base_array structure to initialize.
 * @param ndims  Number of dimensions.
 * @param ap     Variable argument list containing ndims dimension size values
 *               (each of type _index_t).
 *
 * @return Total number of elements in the array (product of all dimension sizes).
 *
 * @pre ap must contain exactly ndims dimension size arguments of type _index_t.
 *
 * @note The caller is responsible for allocating the actual data buffer separately
 *       and assigning it to dest->data. This function only allocates the metadata
 *       (dimension information).
 *
 * @attention Sets dest->flexible to 0. Used internally by type-specific allocation
 *            functions like alloc_real_array().
 */
size_t alloc_base_array(base_array_t *dest, int ndims, va_list ap)
{
    int i;
    size_t nr_of_elements = 1;

    dest->ndims = ndims;
    dest->dim_size = size_alloc(ndims);

    for(i = 0; i < ndims; ++i) {
        dest->dim_size[i] = va_arg(ap, _index_t);
        nr_of_elements *= dest->dim_size[i];
    }

    dest->flexible = 0;
    dest->owns_data = 1;

    return nr_of_elements;
}

/* The elements and the sizes of an owned array share one counted block:
   [rc][elements][OMC_RC_IMMORTAL][dim_size...][1...]. The immortal word makes
   the retain/release of dim_size in omc_array_retain/release no-ops, so the
   sizes go with data. Unused size slots hold 1. */
#define OMC_ARRAY_MIN_DIM_SLOTS 2

void omc_array_alloc_dims(base_array_t *dest, int ndims, const _index_t *dims, size_t sze)
{
    int i, slots = ndims > OMC_ARRAY_MIN_DIM_SLOTS ? ndims : OMC_ARRAY_MIN_DIM_SLOTS;
    size_t n = 1, bytes;
    mmc_uint_t *hdr;
    char *block;

    for (i = 0; i < ndims; ++i) {
        n *= dims[i];
    }
    bytes = (n * sze + sizeof(mmc_uint_t) - 1) / sizeof(mmc_uint_t) * sizeof(mmc_uint_t);
    block = (char*) omc_alloc_interface.malloc(bytes + sizeof(mmc_uint_t) + slots * sizeof(_index_t));
    hdr = (mmc_uint_t*) (block + bytes);
    *hdr = OMC_RC_IMMORTAL;
    dest->dim_size = (_index_t*) (hdr + 1);
    for (i = 0; i < slots; ++i) {
        dest->dim_size[i] = i < ndims ? dims[i] : 1;
    }
    dest->ndims = ndims;
    dest->data = block;
    dest->flexible = 0;
    dest->owns_data = 1;
}

void omc_array_alloc_1d(base_array_t *dest, _index_t n, size_t sze)
{
    omc_array_alloc_dims(dest, 1, &n, sze);
}

void omc_array_alloc_2d(base_array_t *dest, _index_t r, _index_t c, size_t sze)
{
    _index_t dims[2];
    dims[0] = r;
    dims[1] = c;
    omc_array_alloc_dims(dest, 2, dims, sze);
}

void omc_array_alloc_like(base_array_t *dest, const base_array_t *source, size_t sze)
{
    omc_check(base_array_ok(source));
    omc_array_alloc_dims(dest, source->ndims, source->dim_size, sze);
    dest->flexible = source->flexible;
}

void omc_array_alloc_cat(base_array_t *dest, const base_array_t *source, int k, _index_t size_k, size_t sze)
{
    _index_t local[8], *dims = source->ndims <= 8 ? local : (_index_t*) malloc(source->ndims * sizeof(_index_t));
    int i;

    for (i = 0; i < source->ndims; ++i) {
        dims[i] = source->dim_size[i];
    }
    dims[k - 1] = size_k;
    omc_array_alloc_dims(dest, source->ndims, dims, sze);
    if (dims != local) {
        free(dims);
    }
}

size_t omc_array_alloc_va(base_array_t *dest, int ndims, size_t sze, va_list ap)
{
    _index_t local[8], *dims = ndims <= 8 ? local : (_index_t*) malloc(ndims * sizeof(_index_t));
    int i;

    for (i = 0; i < ndims; ++i) {
        dims[i] = va_arg(ap, _index_t);
    }
    omc_array_alloc_dims(dest, ndims, dims, sze);
    if (dims != local) {
        free(dims);
    }
    return base_array_nr_of_elements(*dest);
}

void omc_array_index_alloc(const base_array_t *source, const index_spec_t *spec, base_array_t *dest, size_t sze)
{
    _index_t local[8], *dims;
    int i, j;

    omc_check(base_array_ok(source));
    omc_check(index_spec_ok(spec));
    omc_check(index_spec_fit_base_array(spec, source));
    dims = spec->ndims <= 8 ? local : (_index_t*) malloc(spec->ndims * sizeof(_index_t));
    for (i = 0, j = 0; i < spec->ndims; ++i) {
        if (spec->index_type[i] != 'S') {
            dims[j++] = spec->index_type[i] == 'A' ? spec->dim_size[i] : source->dim_size[i];
        }
    }
    if (j == 0) {
        dims[j++] = 0;
    }
    omc_array_alloc_dims(dest, j, dims, sze);
    if (dims != local) {
        free(dims);
    }
}

/* source[start:stop] of an array of scalars, as index_alloc_<t>_array makes
   it from the index spec of the range. 0 for a range that does not fit, which
   the caller hands to index_alloc_<t>_array to report. */
int omc_array_slice_range(const base_array_t *source, _index_t start, _index_t stop, base_array_t *dest, size_t sze)
{
    _index_t n = stop >= start ? stop - start + 1 : 0;

    if (source->ndims != 1 || (n > 0 && (start < 1 || stop > source->dim_size[0]))) {
        return 0;
    }
    omc_array_alloc_dims(dest, 1, &n, sze);
    memcpy(dest->data, (const char*) source->data + (size_t) (start - 1) * sze, (size_t) n * sze);
    return 1;
}

_index_t* omc_index_alloc(omc_index_buf_t *buf, int n)
{
    buf->rc = OMC_RC_IMMORTAL;
    return n <= 8 ? buf->d : size_alloc(n);
}

/**
 * @brief Copy dimension specification from one array to another.
 *
 * Creates a copy of the dimension metadata (number of dimensions and dimension sizes)
 * from source array to destination array. Does not copy the data pointer.
 *
 * @param source  Source array to copy specification from.
 * @param dest    Destination array to copy specification to.
 *
 * @pre source must be a valid base_array structure.
 *
 * @note The destination array should have an uninitialized dim_size pointer,
 *       as new memory will be allocated for it.
 */
void clone_base_array_spec(const base_array_t *source, base_array_t *dest)
{
    int i;
    omc_check(base_array_ok(source));

    dest->ndims = source->ndims;
    dest->dim_size = size_alloc(dest->ndims);
    omc_check(dest->dim_size);

    for(i = 0; i < dest->ndims; ++i) {
        dest->dim_size[i] = source->dim_size[i];
    }

    dest->flexible = source->flexible;
    dest->owns_data = 1;
}

/**
 * @brief Calculate flat index using index specification.
 *
 * Converts multi-dimensional indices with an index specification into a flat 1D index.
 * Handles both scalar indexing and array slicing specifications.
 *
 * @param ndims    Number of dimensions.
 * @param idx_vec  Array of indices (0-based).
 * @param arr      Base array containing dimension information.
 * @param spec     Index specification defining how to map indices.
 *
 * @return Flat 1D index for array element access.
 *
 * @pre idx_vec must have exactly ndims elements.
 * @pre spec and arr dimensions must be compatible.
 * @pre All indices and specifications must be valid and within bounds.
 *
 * @note idx_vec uses 0-based indexing while spec uses 1-based indexing.
 */
size_t calc_base_index_spec(int ndims, const _index_t *idx_vec,
                            const base_array_t *arr, const index_spec_t *spec)
{
    int i;
    int d2;
    size_t index = 0;

    /* index_spec_fit_base_array is O(size of spec); the callers check it once */
    omc_check_return(base_array_ok(arr), 0);
    omc_check_return(index_spec_ok(spec), 0);
    omc_check_return((ndims == arr->ndims) && (ndims == spec->ndims), 0);

    index = 0;
    for(i = 0; i < ndims; ++i) {
        int d = idx_vec[i];
        if(spec->index_type[i] != 'W') {
            d2 = spec->index[i][d] - 1;
        } else {
            d2 = d;
        }
        index = (index * arr->dim_size[i]) + d2;
    }

    return index;
}

/**
 * @brief Calculate flat index from 0-based multi-dimensional indices.
 *
 * Converts multi-dimensional indices (0-based) into a flat 1D index using row-major order.
 *
 * @param ndims    Number of dimensions.
 * @param idx_vec  Array of 0-based indices.
 * @param arr      Base array containing dimension information.
 *
 * @return Flat 1D index for array element access.
 *
 * @pre idx_vec must have exactly ndims elements.
 * @pre All indices must be within valid bounds.
 */
size_t calc_base_index(int ndims, const _index_t *idx_vec, const base_array_t *arr)
{
    int i;
    size_t index = 0;
    omc_check_return(ndims == arr->ndims, 0);

    for(i = 0; i < ndims; ++i) {
        /* Assert that idx_vec[i] is not out of bounds */
        index = (index * arr->dim_size[i]) + idx_vec[i];
    }

    return index;
}

/**
 * @brief Calculate flat index from dimension sizes and 1-based subscripts.
 *
 * Calculates a flat 1D index from variable argument lists containing dimension
 * sizes followed by 1-based subscripts. Includes bounds checking with assertions.
 *
 * @param ndims  Number of dimensions.
 * @param ...    Variable arguments: first ndims values are dimension sizes,
 *               next ndims values are 1-based subscripts.
 *
 * @return Flat 1D index for array element access.
 *
 * @attention Asserts on any out-of-bounds subscript.
 * @attention Subscripts are converted from 1-based to 0-based internally.
 */
size_t calc_base_index_dims_subs(int ndims,...)
{

    int i;
    size_t index;

    _index_t *dims = (_index_t*)omc_alloc_interface.malloc(sizeof(_index_t)*ndims);
    _index_t *subs = (_index_t*)omc_alloc_interface.malloc(sizeof(_index_t)*ndims);

    va_list ap;
    va_start(ap,ndims);
    for(i = 0; i < ndims; ++i) {
        dims[i] = va_arg(ap, _index_t);
    }
    for(i = 0; i < ndims; ++i) {
        subs[i] = va_arg(ap, _index_t) - 1;
    }
    va_end(ap);

    index = 0;
    for(i = 0; i < ndims; ++i) {
        if (subs[i] < 0 || subs[i] >= dims[i]) {
          omc_assert(NULL, omc_dummyFileInfo, "Dimension %d has bounds 1..%d, got array subscript %d", i+1, dims[i], subs[i]+1);
          return 0;
        }
        index = (index * dims[i]) + subs[i];
    }


    return index;
}

/**
 * @brief Calculate flat index from 1-based subscripts in a variable argument list.
 *
 * Converts 1-based subscripts from a va_list into a flat 0-based index.
 * Includes bounds checking with assertions.
 *
 * @param source  Base array containing dimension information.
 * @param ndims   Number of dimensions.
 * @param ap      Variable argument list containing ndims 1-based subscripts.
 *
 * @return Flat 1D (0-based) index for array element access.
 *
 * @pre ap must contain exactly ndims subscript values (1-based).
 *
 * @attention Asserts on any out-of-bounds subscript.
 * @attention Input subscripts are 1-based; output index is 0-based.
 */
size_t calc_base_index_va(const base_array_t *source, int ndims, va_list ap)
{
    int i;
    size_t index;

    index = 0;
    for(i = 0; i < ndims; ++i) {
        int sub_i = va_arg(ap, _index_t) - 1;
        if (sub_i < 0 || sub_i >= source->dim_size[i]) {
          omc_assert(NULL, omc_dummyFileInfo, "Dimension %d has bounds 1..%d, got array subscript %d", i+1, source->dim_size[i], sub_i+1);
          return 0;
        }
        index = (index * source->dim_size[i]) + sub_i;
    }

    return index;
}

void omc_array_wrap(base_array_t *dest, void *data, int ndims, const _index_t *dims)
{
    int i;

    dest->data = data;
    dest->ndims = ndims;
    dest->dim_size = size_alloc(ndims);
    for (i = 0; i < ndims; ++i) {
        dest->dim_size[i] = dims[i];
    }
    dest->flexible = 0;
    dest->owns_data = 0;
}

void omc_array_vector(threadData_t *threadData, const base_array_t *src, base_array_t *dest, size_t sze, const char *exp)
{
    int i, n = 0;
    size_t len = base_array_nr_of_elements(*src);

    for (i = 0; i < src->ndims; ++i) {
        if (src->dim_size[i] > 1) {
            n++;
        }
    }
    if (n > 1) {
        raiseStreamPrint(threadData, "Called vector with >1 dimensions with size >1: %s", exp);
    }
    simple_alloc_1d_base_array(dest, (int) len, generic_alloc((int) len, sze));
    memcpy(dest->data, src->data, len * sze);
}

int omc_array_alloc_stacked(base_array_t *dest, int n, const base_array_t *elts, size_t sze)
{
    int i;

    if (!check_base_array_dim_sizes(elts, n)) {
        return 0;
    }
    dest->ndims = elts[0].ndims + 1;
    dest->dim_size = size_alloc(dest->ndims);
    dest->dim_size[0] = n;
    for (i = 0; i < elts[0].ndims; ++i) {
        dest->dim_size[i + 1] = elts[0].dim_size[i];
    }
    dest->flexible = 0;
    dest->owns_data = 1;
    dest->data = generic_alloc(n * base_array_nr_of_elements(elts[0]), sze);
    return 1;
}

void omc_array_alloc_arrays(base_array_t *dest, int n, const base_array_t *elts, size_t sze)
{
    int i;
    size_t c = 0, m;

    if (!omc_array_alloc_stacked(dest, n, elts, sze)) {
        return;
    }
    for (i = 0; i < n; ++i) {
        m = base_array_nr_of_elements(elts[i]);
        memcpy((char*)dest->data + c * sze, elts[i].data, m * sze);
        c += m;
    }
}

/* `matrix(a)` as the C templates write it: dimensions past the second must
 * have size 1; dest gets a copy of the data. */
void omc_matrix_alloc(threadData_t *threadData, const base_array_t *a, size_t sze, base_array_t *dest)
{
    int dim;
    _index_t n;
    void *data;

    for (dim = 3; dim <= a->ndims; dim++) {
        if (size_of_dimension_base_array(*a, dim) != 1) {
            raiseStreamPrint(threadData, "Invalid dimension %d of argument to matrix, expected dimension size 1 but got %d.", dim, (int) size_of_dimension_base_array(*a, dim));
            break;
        }
    }
    n = base_array_nr_of_elements(*a);
    data = omc_alloc_interface.malloc(sze * n);
    memcpy(data, a->data, sze * n);
    simple_alloc_2d_base_array(dest, size_of_dimension_base_array(*a, 1), size_of_dimension_base_array(*a, 2), data);
}

int omc_matrix_product_fits(const base_array_t *a, const base_array_t *b)
{
    omc_check_return(a->ndims >= 1 && a->ndims <= 2 && b->ndims >= 1 && b->ndims <= 2 && a->ndims + b->ndims > 2, 0);
    if (a->dim_size[a->ndims - 1] != b->dim_size[0]) {
        if (a->ndims == 1) {
            omc_assert(NULL, omc_dummyFileInfo, "The sizes of a matrix product do not fit: [%d] * [%d, %d].", (int) a->dim_size[0], (int) b->dim_size[0], (int) b->dim_size[1]);
        } else if (b->ndims == 1) {
            omc_assert(NULL, omc_dummyFileInfo, "The sizes of a matrix product do not fit: [%d, %d] * [%d].", (int) a->dim_size[0], (int) a->dim_size[1], (int) b->dim_size[0]);
        } else {
            omc_assert(NULL, omc_dummyFileInfo, "The sizes of a matrix product do not fit: [%d, %d] * [%d, %d].", (int) a->dim_size[0], (int) a->dim_size[1], (int) b->dim_size[0], (int) b->dim_size[1]);
        }
        return 0;
    }
    return 1;
}

_index_t omc_array_cat_size(int k, int n, const base_array_t *elts)
{
    int i, j;
    _index_t size_k = 0;

    omc_check_return(n > 0, -1);
    if (k < 1 || k > elts[0].ndims) {
        omc_assert(NULL, omc_dummyFileInfo, "cat(%d, ...) of arrays with %d dimensions.", k, elts[0].ndims);
        return -1;
    }
    for (i = 0; i < n; i++) {
        if (elts[i].ndims != elts[0].ndims) {
            omc_assert(NULL, omc_dummyFileInfo, "The arrays of cat(%d, ...) have different numbers of dimensions: %d and %d.", k, elts[0].ndims, elts[i].ndims);
            return -1;
        }
        for (j = 0; j < elts[0].ndims; j++) {
            if (j != k - 1 && elts[i].dim_size[j] != elts[0].dim_size[j]) {
                omc_assert(NULL, omc_dummyFileInfo, "Dimension %d of the arrays of cat(%d, ...) has different sizes: %d and %d.", j + 1, k, (int) elts[0].dim_size[j], (int) elts[i].dim_size[j]);
                return -1;
            }
        }
        size_k += elts[i].dim_size[k - 1];
    }
    return size_k;
}

int omc_array_cat_fits(int k, const base_array_t *dest, int n, const base_array_t *elts)
{
    int j;
    _index_t size_k = omc_array_cat_size(k, n, elts);

    if (size_k < 0) {
        return 0;
    }
    omc_check_return(dest->ndims == elts[0].ndims, 0);
    for (j = 0; j < dest->ndims; j++) {
        omc_check_return(dest->dim_size[j] == (j == k - 1 ? size_k : elts[0].dim_size[j]), 0);
    }
    return 1;
}

static void omc_array_cat_copy(int k, base_array_t *dest, int n, const base_array_t *elts, size_t sze)
{
    int i, r;
    size_t n_sub = 1, n_super = 1, c = 0, part;

    for (i = 0; i < k - 1; i++) {
        n_super *= elts[0].dim_size[i];
    }
    for (i = k; i < elts[0].ndims; i++) {
        n_sub *= elts[0].dim_size[i];
    }
    for (i = 0; i < (int) n_super; i++) {
        for (r = 0; r < n; r++) {
            part = elts[r].dim_size[k - 1] * n_sub;
            memcpy((char*)dest->data + c * sze, (const char*)elts[r].data + i * part * sze, part * sze);
            c += part;
        }
    }
}

void omc_array_cat(int k, base_array_t *dest, int n, const base_array_t *elts, size_t sze)
{
    if (omc_array_cat_fits(k, dest, n, elts)) {
        omc_array_cat_copy(k, dest, n, elts, sze);
    }
}

void omc_array_cat_alloc(int k, base_array_t *dest, int n, const base_array_t *elts, size_t sze)
{
    _index_t size_k = omc_array_cat_size(k, n, elts);

    if (size_k >= 0) {
        omc_array_alloc_cat(dest, &elts[0], k, size_k, sze);
        omc_array_cat_copy(k, dest, n, elts, sze);
    }
}

size_t omc_array_bounds_error(int dim, _index_t dim_size, _index_t sub)
{
    omc_assert(NULL, omc_dummyFileInfo, "Dimension %d has bounds 1..%d, got array subscript %d", dim, (int)dim_size, (int)sub);
    return 0;
}

/**
 * @brief Get the number of dimensions in an array.
 *
 * @param[in] a  The base array structure.
 *
 * @return Number of dimensions (ndims).
 *
 * @pre a must be a valid base_array structure.
 */
int ndims_base_array(const base_array_t* a)
{
    omc_check_return(base_array_ok(a), 0);
    return a->ndims;
}

/**
 * @brief Clone array dimensions in reversed order.
 *
 * Creates a copy of the source array's dimension specification but with
 * dimensions in reverse order. For example, a 2x3x4 array becomes 4x3x2.
 *
 * @param source  The source array with dimensions to reverse.
 * @param dest    The destination array where reversed dimensions are stored.
 *
 * @pre source must be a valid base_array structure.
 * @pre dest must not be NULL.
 * @attention Allocates new memory for dest->dim_size; caller is responsible
 *            for cleanup.
 */
void clone_reverse_base_array_spec(const base_array_t* source, base_array_t* dest)
{
    int i;
    omc_check(base_array_ok(source));

    dest->ndims = source->ndims;
    dest->dim_size = size_alloc(dest->ndims);
    dest->owns_data = 1;
    omc_check(dest->dim_size);

    for(i = 0; i < dest->ndims; ++i) {
        dest->dim_size[i] = source->dim_size[dest->ndims - 1 - i];
    }
}

/**
 * @brief Allocate and initialize index vectors for indexed assignment.
 *
 * Prepares index iteration structures for assigning elements to a destination
 * array via an index specification. Allocates vectors for tracking current
 * indices and dimension sizes in the indexed assignment operation.
 *
 * #### Example
 * For assigning a 4x5 source array to elements dest[2, :, :] of a 3x4x5 array,
 * this initializes the iteration indices and size boundaries.
 *
 * @param source      The source array being assigned.
 * @param dest        The destination array being assigned to.
 * @param dest_spec   The index specification defining target locations in dest.
 * @param _idx_vec1   Output: current iteration indices for destination.
 * @param _idx_size   Output: dimension size boundaries for destination iteration.
 *
 * @pre source must be a valid base_array with dimensions matching indexed dest.
 * @pre dest must be a valid base_array structure.
 * @pre dest_spec must be valid and fit the dest array.
 * @pre _idx_vec1 and _idx_size must be valid pointers to _index_t*.
 */
void indexed_assign_base_array_size_alloc(const base_array_t *source, base_array_t *dest, const index_spec_t *dest_spec, _index_t** _idx_vec1, _index_t** _idx_size)
{
    _index_t* idx_vec1;
    _index_t* idx_size;
    int i, j;
    omc_check(base_array_ok(source));
    omc_check(base_array_ok(dest));
    omc_check(index_spec_ok(dest_spec));
    omc_check(index_spec_fit_base_array(dest_spec, dest));
    for(i = 0,j = 0; i < dest_spec->ndims; ++i) {
        if(dest_spec->index_type[i] != 'S') {
            ++j;
        }
    }
    omc_check(j == source->ndims);
    omc_check(index_spec_nr_of_elements(dest_spec, dest) == base_array_nr_of_elements(*source));

    idx_vec1 = size_alloc(dest->ndims);
    idx_size = size_alloc(dest_spec->ndims);

    for(i = 0; i < dest_spec->ndims; ++i) {
        idx_vec1[i] = 0;

        if(dest_spec->index_type[i] != 'W') {
            idx_size[i] = imax(dest_spec->dim_size[i],1);
        } else { /* is 'W' */
            idx_size[i] = dest->dim_size[i];
        }
    }
    *_idx_vec1 = idx_vec1;
    *_idx_size = idx_size;
}

void omc_array_retain(base_array_t *a)
{
    if (!a) {
        return;
    }
    if (a->owns_data) {
        omc_rc_retain_inline(a->data);
    }
    omc_rc_retain_inline(a->dim_size);
}

void omc_array_release(base_array_t *a)
{
    if (!a) {
        return;
    }
    /* First: dim_size may live in the block that data frees. */
    omc_rc_release_inline(a->dim_size);
    if (a->owns_data) {
        omc_rc_release_inline(a->data);
    }
    a->data = NULL;
    a->dim_size = NULL;
    a->ndims = 0;
    a->owns_data = 0;
}

void omc_record_array_release(base_array_t *a, void (*release)(void*), size_t elem_size)
{
    if (a && a->owns_data && a->data && omc_rc_is_last(a->data)) {
        size_t i, n = omc_array_nr_of_elements_p(a);
        char *elems = (char*) a->data;
        for (i = 0; i < n; ++i) {
            release(elems + i*elem_size);
        }
    }
    omc_array_release(a);
}

void omc_string_array_release(base_array_t *a)
{
    if (a && a->owns_data && a->data && omc_rc_is_last(a->data)) {
        size_t i, n = omc_array_nr_of_elements_p(a);
        modelica_string *elems = (modelica_string*) a->data;
        for (i = 0; i < n; ++i) {
            omc_string_release(elems[i]);
        }
    }
    omc_array_release(a);
}

/**
 * @brief Write vector into null-terminated string.
 *
 * Scalars are written as `v`, vectors as `{v1, v2, ...}`. If `buffer` is too
 * small the output is truncated with `"...}"`.
 *
 * @param source          Vector to write to `buffer`.
 * @param isScalar        Treat vector of length one as scalar.
 * @param format_element  Writes element `i` of `data` into a buffer, like `snprintf`.
 * @param buffer          Buffer to write into.
 * @param bufsize         Length of `buffer`.
 */
void base_vector_to_string(const base_array_t *source,
                           modelica_boolean isScalar,
                           base_array_format_element_t format_element,
                           char *buffer,
                           size_t bufsize)
{
    _index_t i;
    size_t pos = 0;
    int ret;
    size_t remaining;

    /* Validate input parameters */
    if (buffer == NULL || bufsize == 0) {
        return;
    }
    buffer[0] = '\0';

    omc_check(base_array_ok(source));
    omc_check(source->ndims == 1);

    if (isScalar && source->ndims == 1 && source->dim_size[0] == 1)
    {
        /* Write scalar into buffer */
        format_element(buffer + pos, bufsize - pos, source->data, 0);
        return;
    }

    /* Start brace */
    ret = snprintf(buffer + pos, (bufsize > pos) ? bufsize - pos : 0, "{");
    if (ret < 0) ret = 0;
    if ((size_t)ret >= bufsize - pos) {
        return;
    }
    pos += (size_t)ret;

    for (i = 0; i < source->dim_size[0]; i++)
    {
        remaining = (bufsize > pos) ? bufsize - pos : 0;

        /* If not enough room to write an element, try to append "...}" and stop */
        if (remaining <= 5) {
            snprintf(buffer + pos, remaining, "...}");
            return;
        }

        /* Format element, use comma+space for non-last elements */
        ret = format_element(buffer + pos, remaining, source->data, i);
        if (ret >= 0 && (size_t)ret < remaining && i < source->dim_size[0] - 1) {
            ret += snprintf(buffer + pos + ret, remaining - ret, ", ");
        }

        if (ret < 0) ret = 0;
        if (ret >= remaining - 5) {
            /* Not enough space for more elements; try to write "...}" instead */
            snprintf(buffer + pos, remaining, "...}");
            return;
        }
        pos += (size_t)ret;
    }

    /* Append closing brace */
    remaining = (bufsize > pos) ? bufsize - pos : 0;
    if (remaining > 0) {
        snprintf(buffer + pos, remaining, "}");
    }
}

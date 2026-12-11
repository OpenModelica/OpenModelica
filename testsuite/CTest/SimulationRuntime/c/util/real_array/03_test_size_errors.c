#include <stdio.h>
#include <pthread.h>

#include "util/omc_init.h"
#include "util/real_array.h"

static threadData_t thread;

static int check(const char *what, int expectError)
{
  int ok = thread.errorState == expectError;
  if (!ok) {
    fprintf(stderr, "Test failed: %s: error state %d, expected %d\n", what, thread.errorState, expectError);
  }
  thread.errorState = 0;
  return ok;
}

/**
 * @brief Array functions with operands of sizes that do not fit report an
 * error and return without writing.
 *
 * @return int  Return 0 on test success, 1 otherwise.
 */
int main(void)
{
  int ok = 1;
  real_array a, b, m22, m23, x5, dest = {0}, res;

  mmc_init_nogc();
  pthread_setspecific(mmc_thread_data_key, &thread);

  simple_alloc_1d_real_array(&a, 2);
  simple_alloc_1d_real_array(&b, 3);
  simple_alloc_2d_real_array(&m22, 2, 2);
  simple_alloc_2d_real_array(&m23, 2, 3);
  alloc_real_array(&x5, 5, 1, 1, 1, 1, 2);

  array_alloc_real_array(&dest, 2, a, b);
  ok &= check("{a, b} of sizes 2 and 3", 1) && dest.data == NULL;
  array_alloc_real_array(&dest, 2, a, a);
  ok &= check("{a, a}", 0) && dest.ndims == 2 && dest.dim_size[0] == 2 && dest.dim_size[1] == 2;
  omc_array_release(&dest);
  array_alloc_real_array(&dest, 2, x5, x5);
  ok &= check("{x, x} of 5 dimensions", 0) && dest.ndims == 6;
  omc_array_release(&dest);

  cat_alloc_real_array(1, &dest, 2, &m22, &m23);
  ok &= check("cat(1, [2, 2], [2, 3])", 1) && dest.data == NULL;
  cat_alloc_real_array(2, &dest, 2, &m22, &m23);
  ok &= check("cat(2, [2, 2], [2, 3])", 0) && dest.dim_size[0] == 2 && dest.dim_size[1] == 5;
  omc_array_release(&dest);

  res = mul_alloc_real_matrix_product_smart(m22, b);
  ok &= check("[2, 2] * [3]", 1) && res.data == NULL;
  res = mul_alloc_real_matrix_product_smart(m23, b);
  ok &= check("[2, 3] * [3]", 0) && res.ndims == 1 && res.dim_size[0] == 2;
  omc_array_release(&res);

  ok &= size_of_dimension_base_array(a, 2) == 0;
  ok &= check("size(a, 2) of a vector", 1);

  if (ok)
  {
    printf("All tests passed!\n");
    return 0;
  }
  else
  {
    printf("Some tests failed!\n");
    return 1;
  }
}

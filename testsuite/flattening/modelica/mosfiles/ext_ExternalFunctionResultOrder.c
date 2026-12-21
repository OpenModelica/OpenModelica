int f1234(int* t1, int* t2, int* t3)
{
  *t1 = 1;
  *t2 = 2;
  *t3 = 3;
  return 4;
}

/* The FORTRAN 77 name of f1234 */
int f1234_(int* t1, int* t2, int* t3)
{
  return f1234(t1, t2, t3);
}

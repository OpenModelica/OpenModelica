/* Both have the name of a function of the simulation runtime. */
double bisection(double a, double b)
{
  return 0.5*(a + b);
}

double matVecMult(double x)
{
  return 2.0*bisection(x, 3.0*x);
}

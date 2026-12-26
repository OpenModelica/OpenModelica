/* Two shared libraries: the outer one needs the inner one. */
#ifdef INNER
double fmuInner(double u) { return 2 * u; }
#else
void ModelicaFormatWarning(const char *string, ...);
double fmuInner(double u);
double fmuOuter(double u) {
  if (u > 1e3) {
    ModelicaFormatWarning("fmuOuter: u = %g is too large", u);
  }
  return fmuInner(u) + 1;
}
#endif

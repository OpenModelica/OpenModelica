/* Two shared libraries: the outer one needs the inner one. */
#ifdef INNER
double fmuInner(double u) { return 2 * u; }
#else
double fmuInner(double u);
double fmuOuter(double u) { return fmuInner(u) + 1; }
#endif

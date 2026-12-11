/* Linked into every Rust library and program of the x86-64 Linux nightly
   (-Clink-arg): their calls of hypot and hypotf resolve to these, which call
   the versions that EL 9 has (see linux-glibc-compat.h). */
double omc_compat_hypot(double, double);
float omc_compat_hypotf(float, float);
__asm__(".symver omc_compat_hypot, hypot@GLIBC_2.2.5");
__asm__(".symver omc_compat_hypotf, hypotf@GLIBC_2.2.5");

__attribute__((visibility("hidden"))) double hypot(double x, double y)
{
  return omc_compat_hypot(x, y);
}

__attribute__((visibility("hidden"))) float hypotf(float x, float y)
{
  return omc_compat_hypotf(x, y);
}

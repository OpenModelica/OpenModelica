/* Force-included (CFLAGS, CXXFLAGS) into the x86-64 Linux nightly, which is
   built on Ubuntu 22.04: binds the symbols whose default versions are newer
   than EL 9 (glibc 2.34, GCC 11) to the older versions that it has.
   linux-glibc-compat.c does the same for the Rust code. */
#if defined(__linux__) && defined(__x86_64__) && !defined(__ASSEMBLER__)
__asm__(".symver hypot, hypot@GLIBC_2.2.5");
__asm__(".symver hypotf, hypotf@GLIBC_2.2.5");
#ifdef __cplusplus
__asm__(".symver _ZNSt18condition_variable4waitERSt11unique_lockISt5mutexE, "
        "_ZNSt18condition_variable4waitERSt11unique_lockISt5mutexE@GLIBCXX_3.4.11");
#endif
#endif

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


#include "../ModelicaUtilities.h"
#include "utility.h"
#include "omc_init.h"
#include "modelica_string.h"
#include "omc_box.h"
#include "omc_file.h"
#include "omc_strdup.h"
#include "../simulation_data.h"
#include "../simulation/options.h"
#include <string.h>
#include <stdint.h>
#include <ctype.h>
#include <errno.h>
#include <float.h>
#include <limits.h>
#include <limits.h>
#if !defined(_MSC_VER)
#include <strings.h>
#endif

modelica_real real_int_pow(threadData_t *threadData, modelica_real base, modelica_integer n)
{
  modelica_real result = 1.0;
  modelica_integer m = n < 0;
  if(m)
  {
    if(base == 0.0)
      omc_assert(threadData, omc_dummyFileInfo, "Model error. 0^(%i) is not defined", n);
    n = -n;
  }
  while(n != 0)
  {
    if((n % 2) != 0)
    {
      result *= base;
      n--;
    }
    base *= base;
    n /= 2;
  }
  return m ? (1 / result) : result;
}

/* Whether exact_pow can be used: it needs fused multiply-add. */
#if defined(__FMA__) || defined(__ARM_FEATURE_FMA)
#define EXACT_POW_TARGET
#define HAS_EXACT_POW() 1
#elif defined(__x86_64__) && defined(__GNUC__)
#include <cpuid.h>
#define EXACT_POW_TARGET __attribute__((target("fma")))
#define HAS_EXACT_POW() cpu_has_fma()
/* __builtin_cpu_supports needs the library of the compiler, and an FMU can be
 * linked without it. */
static int cpu_has_fma(void)
{
  static int known = -1;
  if(known < 0)
  {
    unsigned int a, b, c, d, saved = 0;
    if(__get_cpuid(1, &a, &b, &c, &d) && (c & bit_FMA) && (c & bit_OSXSAVE))
      __asm__("xgetbv" : "=a"(saved), "=d"(d) : "c"(0));
    known = (saved & 6) == 6; /* the operating system saves the AVX registers */
  }
  return known;
}
#endif

#if defined(EXACT_POW_TARGET)
/* (x + xe) *= (y + ye), where xe and ye are rounding errors */
#define EXACT_MUL(x, xe, y, ye) \
  do { \
    const modelica_real product = (x)*(y); \
    xe = __builtin_fma(x, y, -product) + ((x)*(ye) + (xe)*(y)); \
    x = product; \
  } while(0)

/* pow(base, halves/2) with the same bits, but faster. The power is r + re with
 * about 100 bits. pow decides if that is too close to the middle of two numbers,
 * or if a part can overflow or underflow. */
EXACT_POW_TARGET static inline __attribute__((always_inline))
modelica_real exact_pow(modelica_real base, modelica_real exponent, int halves)
{
  const int size = halves < 0 ? -halves : halves;
  modelica_real r = 1.0, re = 0.0, p = base, pe = 0.0, h;
  int bit, first = 1;
  if(size & 1)
  {
    if(!(base > 1e-250))
      return pow(base, exponent);
    r = __builtin_sqrt(base);
    re = __builtin_fma(-r, r, base)/(r + r);
    first = 0;
  }
  for(bit = 2; bit <= size; bit *= 2)
  {
    if(bit > 2)
      EXACT_MUL(p, pe, p, pe);
    if((size & bit) && first)
    {
      r = p;
      re = pe;
      first = 0;
    }
    else if(size & bit)
      EXACT_MUL(r, re, p, pe);
  }
  if(halves < 0)
  {
    h = 1.0/r;
    re = h*(__builtin_fma(-h, r, 1.0) - h*re);
    r = h;
  }
  h = r + re;
  if(fabs(h) > 1e-250 && fabs(h) < 1e250 && h + ((r - h) + re)*1.1 == h)
    return h;
  return pow(base, exponent);
}

/* exact_pow with code for each exponent */
#define EXACT_POW_CASE(n) case n: return exact_pow(base, exponent, n); case -(n): return exact_pow(base, exponent, -(n));
#define EXACT_POW_CASES(n) EXACT_POW_CASE(n) EXACT_POW_CASE(n + 1) EXACT_POW_CASE(n + 2) EXACT_POW_CASE(n + 3)
EXACT_POW_TARGET static __attribute__((noinline))
modelica_real exact_pow_switch(modelica_real base, modelica_real exponent, int halves)
{
  switch(halves)
  {
    EXACT_POW_CASES(1)
    EXACT_POW_CASES(5)
    EXACT_POW_CASES(9)
    EXACT_POW_CASES(13)
    default: return pow(base, exponent);
  }
}
#endif

modelica_real real_real_pow(modelica_real base, modelica_real exponent)
{
  modelica_real n, k;
#if defined(EXACT_POW_TARGET)
  /* 2*|exponent| if it is an integer from 1 to 16, by the first 16 bits of the number */
  static const signed char halves_of[0x41] = {
    [0x00] = 1, [0x10] = 2, [0x18] = 3, [0x20] = 4, [0x24] = 5, [0x28] = 6, [0x2C] = 7, [0x30] = 8, [0x32] = 9,
    [0x34] = 10, [0x36] = 11, [0x38] = 12, [0x3A] = 13, [0x3C] = 14, [0x3E] = 15, [0x40] = 16
  };
  uint64_t bits;

  memcpy(&bits, &exponent, sizeof(bits));
  bits = (bits & 0x7FFFFFFFFFFFFFFFULL) - 0x3FE0000000000000ULL;
  if((bits & 0xFFFFFFFFFFFFULL) == 0 && bits >> 48 <= 0x40 && halves_of[bits >> 48])
  {
    const int halves = halves_of[bits >> 48];
    if(exponent == 1.0)
      return base;
    if((base > 0.0 || halves % 2 == 0) && HAS_EXACT_POW())
      return exact_pow_switch(base, exponent, exponent < 0.0 ? -halves : halves);
  }
#endif
  if(base < 0.0)
  {
    n = round(exponent);
    if(fabs(exponent - n) < 1e-10)
      return pow(base, n);
    k = round(1.0 / exponent);
    if(fabs(1.0 / exponent - k) < 1e-10 && fmod(k, 2.0) != 0.0)
      return -pow(-base, exponent);
  }
  return pow(base, exponent);
}

#if !defined(OMC_MINIMAL_RUNTIME)

#include <regex.h>

extern int OpenModelica_regexImpl(const char* str, const char* re, const int maxn, int extended, int ignoreCase, void*(*mystrdup)(const char*), void **outMatches)
{
  regex_t myregex;
  int nmatch=0,i,rc,res;
  int flags = (extended ? REG_EXTENDED : 0) | (ignoreCase ? REG_ICASE : 0) | (maxn ? 0 : REG_NOSUB);
  regmatch_t *matches;
  matches = (regmatch_t*)malloc(maxn*sizeof(regmatch_t));
  assert(matches != NULL);

  memset(&myregex, 1, sizeof(regex_t));
  rc = regcomp(&myregex, re, flags);
  if (rc && maxn == 0) {
    free(matches);
    return 0;
  }
  if (rc) {
    char err_buf[2048] = {0};
    int len = 0;
    len += snprintf(err_buf+len,2040-len,"Failed to compile regular expression: %s with error: ", re);
    regerror(rc, &myregex, err_buf+len, 2048-len);
    regfree(&myregex);
    if (maxn) {
      outMatches[0] = mystrdup(err_buf);
      for (i=1; i<maxn; i++)
        outMatches[i] = mystrdup("");
    }

    free(matches);
    return 0;
  }
  res = regexec(&myregex, str, maxn, matches, 0);
  if (!maxn)
    nmatch += res == 0 ? 1 : 0;
  else if (maxn) {
    char *dup = omc_strdup(str);
    for (i=0; i<maxn; i++) {
      if (!res && matches[i].rm_so != -1) {
        memcpy(dup, str + matches[i].rm_so, matches[i].rm_eo - matches[i].rm_so);
        dup[matches[i].rm_eo - matches[i].rm_so] = '\0';
        outMatches[nmatch++] = mystrdup(dup);
      }
    }
    for (i=nmatch; i<maxn; i++) {
      outMatches[i] = mystrdup("");
    }
    free(dup);
  }

  regfree(&myregex);
  free(matches);

  return nmatch;
}

static char* Modelica_strdup(const char *str)
{
  char *res = ModelicaAllocateString(strlen(str));
  strcpy(res, str);
  return res;
}

extern int OpenModelica_regex(const char* str, const char* re, int maxn, int extended, int sensitive, const char **outMatches)
{
  return OpenModelica_regexImpl(str,re,maxn,extended,sensitive,(void*(*)(const char*)) Modelica_strdup,(void**)outMatches);
}

#endif /* OMC_MINIMAL_RUNTIME */

/* TODO: What is the ifdef for filesystem availability? */

void OpenModelica_updateUriMapping(threadData_t *threadData, void *namesAndDirs)
{
  int i;
  threadData->uriLookup = namesAndDirs;
}

#include <sys/stat.h>

#if defined(_MSC_VER)
#define stat _stat
#else
#include <unistd.h>
#endif

static const char *PATH_NOT_IN_FMU_RESOURCES = "Returning path (%s) not in the resources directory. The FMU might not work as expected if you send it to a different system";

/* if uri starts with X:\ or X:/ */
static int hasDriveLetter(const char* uri)
{
  return strlen(uri) > 2 &&
         ((uri[0] >= 'A' && uri[0] <= 'Z') || (uri[0] >= 'a' && uri[0] <= 'z')) &&
         uri[1]==':' && (uri[2] == '/' || uri[2] == '\\');
}

#if defined(_MSC_VER)
#define strncasecmp _strnicmp
#endif

/* RFC 8089: the path of file:/p, file:///p and file://localhost/p is /p, and
 * that of file://C:/p is C:/p. Another host is not supported. */
static char* fileUriPath(threadData_t *threadData, char *rest, const char *origUri)
{
  if (rest[0] == '/' && rest[1] == '/') {
    char *authority = rest + 2;
    char *end = strchr(authority, '/');
    size_t n = end ? (size_t) (end - authority) : strlen(authority);
    if (n == 2 && isalpha((unsigned char) authority[0]) && authority[1] == ':') {
      rest = authority;
    } else if (n == 0 || (n == 9 && 0 == strncasecmp(authority, "localhost", 9))) {
      rest = authority + n;
    } else {
      omc_assert(threadData, omc_dummyFileInfo, "File URI using hostnames is not supported: %s", origUri);
      return NULL;
    }
  }
  OpenModelica_decode_uri_inplace(rest);
  if (0 == *rest) {
    omc_assert(threadData, omc_dummyFileInfo, "File URI has no path: %s", origUri);
    return NULL;
  }
#if defined(__MINGW32__) || defined(_MSC_VER)
  if (rest[0] == '/' && hasDriveLetter(rest + 1)) {
    rest++;
  }
#endif
  return rest;
}

static modelica_string uriToFilenameRegularPaths(modelica_string uri_om, const char *uri, char buf[PATH_MAX], const char *origUri, const char *resourcesDir)
{
  omc_stat_t stat_buf;
  size_t len, i, j = 0;
  int uriExists = 0==omc_stat(uri, &stat_buf);
  if (resourcesDir) {
    if (strlen(resourcesDir)+strlen(uri)+2 < PATH_MAX) {
      if (hasDriveLetter(uri)) {
        sprintf(buf, "%s/", resourcesDir);
        len = strlen(buf);
        for (i = 0; i < strlen(uri); i++)
          if (uri[i] != ':')
          {
              buf[len+j] = (uri[i] == '\\') ? '/' : uri[i];
              j++;
          }
        buf[len+j]='\0';
      } else {
        sprintf(buf, "%s/%s", resourcesDir, uri);
      }
      if (!uriExists || 0==omc_stat(buf, &stat_buf)) {
        /* The path with resources prepended either exists or the path without resources does not exist
         * So re-run uriToFilenameRegularPaths with resourcesDir prepended to the URI
         */
        char newbuf[PATH_MAX];
        return uriToFilenameRegularPaths(NULL, buf, newbuf, origUri, NULL);
      }
    } else {
      omc_assert_warning(omc_dummyFileInfo, "Path longer than PATH_MAX: %s/%s", resourcesDir, uri);
    }
  }
  if (uriExists) {
    if (resourcesDir) {
      omc_assert_warning(omc_dummyFileInfo, PATH_NOT_IN_FMU_RESOURCES, uri);
    }
    /* This is a file, directory, etc. Can't use open to check this. */
    if (0==realpath(uri, buf)) {
      /* Unexpected; we know the file exists, but realpath failed. Just return the URI */
      omc_assert_warning(omc_dummyFileInfo, "realpath failed for existing path %s: %s", uri, strerror(errno));
      return uri_om ? omc_string_retain(uri_om) : omc_string_new(uri);
    }
    /* Use the realpath result */
    if (S_ISDIR(stat_buf.st_mode)) {
      /* Make directories end with a / if the original URI ends with a / */
      len = strlen(buf);
      if (buf[len-1]!='/' && origUri[strlen(origUri)-1]=='/') {
        if (len+1 >= PATH_MAX) {
          /* Can't fit the path; just return the original URI */
          omc_assert_warning(omc_dummyFileInfo, "Path longer than PATH_MAX: %s/, returning %s", buf, buf);
          return uri_om ? omc_string_retain(uri_om) : omc_string_new(uri);
        }
        strcpy(buf+len, "/");
      }
    }
    return (0==strcmp(uri, buf) && uri_om) ? omc_string_retain(uri_om) : omc_string_new(buf);
  }

  if (uri[0]=='/' || hasDriveLetter(uri)) {
    /* Absolute path */
    return uri_om ? omc_string_retain(uri_om) : omc_string_new(uri);
  }
  if (0==realpath("./", buf)) {
    /* Failed to resolve ./ */
    omc_assert_warning(omc_dummyFileInfo, "realpath failed to resolve ./");
    return uri_om ? omc_string_retain(uri_om) : omc_string_new(uri);
  }
  len = strlen(buf);
  if (len+strlen(uri)+1 >= PATH_MAX) {
    /* Can't fit the path; just return the original URI */
    omc_assert_warning(omc_dummyFileInfo, "Path longer than PATH_MAX: %s/%s, returning %s", buf, uri, uri);
    return uri_om ? omc_string_retain(uri_om) : omc_string_new(uri);
  }
  /* Copy the rest of the URI onto the buffer */
  if (buf[len-1]!='/') {
    buf[len++]='/';
  }
  strcpy(buf+len, uri);
  return omc_string_new(buf);
}

/* (name, directory) pairs sorted by name, for modelica:// URIs: the class list
   omc hands over from its symbol table, or the literal the code generator bakes
   into a simulation. Both are an array box, and differ only in where its length
   comes from. */
#define OMC_URI_TABLE_LEN(X)   OMC_BOX_ARRAY_LEN(X)
#define OMC_URI_TABLE_DATA(X)  (&OMC_BOX_FIELD((X), 1))
#define OMC_URI_NAME_DATA(X)   omc_string_data((modelica_string)(X))

static int findString(const void *name, const void *entry)
{
  return strcmp((const char *) name, OMC_URI_NAME_DATA(((void**)entry)[0]));
}

static modelica_string lookupDirectoryFromName(const char *name, void *nameDirArray)
{
  size_t len;
  void **strs, **obj;

  if (!nameDirArray) {
    return NULL;
  }
  len = OMC_URI_TABLE_LEN(nameDirArray);
  strs = OMC_URI_TABLE_DATA(nameDirArray);
  obj = bsearch(name, strs, len/2, 2*sizeof(void*), findString);
  return obj ? (modelica_string) obj[1] : NULL;
}

static void getIdent(char *str, char *this, char **next)
{
  while (*str != 0 && *str != '.' && *str != '/') {
    *(this++) = *(str++);
  }
  *this = '\0';
  *next = str;
}

/* RFC 3986: decodes %XX only. A '+' is a '+'. */
extern void OpenModelica_decode_uri_inplace(char *src)
{
  char *tmp = src;
  while (*src) {
    if (*src == '%' && isxdigit((unsigned char) src[1]) && isxdigit((unsigned char) src[2])) {
      char buf[3] = {src[1], src[2], '\0'};
      *(tmp++) = (char) strtol(buf, NULL, 16);
      src += 3;
    } else {
      *(tmp++) = *(src++);
    }
  }
  *tmp = '\0';
}

extern modelica_string OpenModelica_uriToFilename_impl(threadData_t *threadData, modelica_string uri_om, const char *resourcesDir)
{
#if defined(_MSC_VER)
#define strncasecmp _strnicmp
#endif

  char buf[PATH_MAX];

  if (omc_string_len(uri_om) <= 0) {
    omc_assert(threadData, omc_dummyFileInfo, "Malformed URI (got an empty string)");
    return omc_string_empty;
  }

  char* uri = (char*)omc_alloc_interface.malloc_atomic(sizeof(char) * (omc_string_len(uri_om)+1));
  strcpy(uri, omc_string_data(uri_om));

  modelica_string dir;
  if (0==strncasecmp(uri, "modelica:", 9)) {
    omc_stat_t stat_buf;
    int slashes = 0;
    /* modelica:/A.B/x, modelica:///A.B/x and the deprecated modelica://A.B/x */
    for (uri += 9; *uri == '/' && slashes < 3; uri++) {
      slashes++;
    }
    getIdent(uri, buf, &uri);
    if (0 == slashes || 0 == *buf) {
      omc_assert(threadData, omc_dummyFileInfo, "Malformed URI (couldn't get a class name): %s", omc_string_data(uri_om));
      return omc_string_empty;
    }
    dir = lookupDirectoryFromName(buf, threadData->uriLookup);
    if (dir==NULL || omc_string_len(dir)==0) {
      omc_assert(threadData, omc_dummyFileInfo, "Failed to lookup URI (is the package loaded?) %s", omc_string_data(uri_om));
      return omc_string_empty;
    }
    if (resourcesDir) {
      if (omc_string_len(dir)+2+strlen(resourcesDir) >= PATH_MAX) {
        omc_assert_warning(omc_dummyFileInfo, "Path longer than PATH_MAX: %s/%s, ignoring the resourcesDir", omc_string_data(dir), resourcesDir);
      } else {
        int dirExists = 0==omc_stat(omc_string_data(dir), &stat_buf);
        sprintf(buf, "%s/%s", omc_string_data(dir), resourcesDir);
        if (!dirExists || 0==omc_stat(buf, &stat_buf)) {
          dir = omc_string_new(buf);
        } else {
          omc_assert_warning(omc_dummyFileInfo, PATH_NOT_IN_FMU_RESOURCES, omc_string_data(dir));
        }
      }
    }
    OpenModelica_decode_uri_inplace(uri);
    /* We found where the package is stored */
    while (1) {
      if (*uri == '.') {
        uri++;
      } else {
        break;
      }
      getIdent(uri, buf, &uri);
      if (0 == *buf) {
        if (*uri == '.') {
          omc_assert(threadData, omc_dummyFileInfo, "Malformed URI (double dot in class name): %s", omc_string_data(uri_om));
          return omc_string_empty;
        }
        break; /* / or end of string */
      }
      if (omc_string_len(dir)+strlen(buf)+1 >= PATH_MAX) {
        omc_assert(threadData, omc_dummyFileInfo, "Failed to resolve URI; path longer than PATH_MAX(%d): %s", PATH_MAX, omc_string_data(uri_om));
        return omc_string_empty;
      }
      /* Move the found ident last in the path */
      memmove(buf+omc_string_len(dir)+1, buf, strlen(buf)+1);
      /* Copy the old directory in there */
      strcpy(buf, omc_string_data(dir));
      buf[omc_string_len(dir)]='/';
      if (!(0==omc_stat(buf, &stat_buf) && S_ISDIR(stat_buf.st_mode))) {
        break;
      }
      dir = omc_string_new(buf);
    }
    while (*uri && *(uri++) != '/') /* Ignore */;
    if (0 == strlen(uri)) {
      /* realpath, etc */
      return uriToFilenameRegularPaths(dir, omc_string_data(dir), buf, omc_string_data(uri_om), NULL);
    }
    if (omc_string_len(dir)+strlen(uri-1) >= PATH_MAX) {
      return omc_string_empty;
    }
    strcpy(buf, omc_string_data(dir));
    strcpy(buf+omc_string_len(dir), uri-1);
    dir = omc_string_new(buf);
    return uriToFilenameRegularPaths(dir, omc_string_data(dir), buf, omc_string_data(uri_om), NULL);
  }
  if (0==strncasecmp(uri, "file:", 5)) {
    char *path = fileUriPath(threadData, uri+5, omc_string_data(uri_om));
    if (!path) {
      return omc_string_empty;
    }
    return uriToFilenameRegularPaths(NULL, path, buf, omc_string_data(uri_om), resourcesDir);
  }
  if (strstr(uri, "://")) {
    omc_assert(threadData, omc_dummyFileInfo, "Unknown URI schema: %s", omc_string_data(uri_om));
    return omc_string_empty;
  }

  return uriToFilenameRegularPaths(uri_om, uri, buf, omc_string_data(uri_om), resourcesDir);
}

/* TODO: Remove this function after @sjoelund is done prototyping */
extern void uriToFilename(threadData_t *threadData)
{
  abort();
}

modelica_real realMaxLit(void)
{
  return DBL_MAX / 2048; /* in case some non-linear or ODE solver tries to add eps to this value */
}

modelica_integer intMaxLit(void)
{
  return INT_MAX;
}

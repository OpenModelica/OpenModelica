model ExternalStringArray
  function totalLength
    input String s[:];
    output Integer n;
    external "C" n = totalLength(s, size(s, 1)) annotation(Include = "
#include <string.h>
static int totalLength(const char **s, int n)
{
  int i, k = 0;
  for (i = 0; i < n; i++) k += (int)strlen(s[i]);
  return k;
}");
  end totalLength;
  String names[2] = {"ab", if time < 0.5 then "c" else "cdef"};
  Integer n = totalLength(names);
end ExternalStringArray;

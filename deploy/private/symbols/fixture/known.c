#include <stdio.h>

#ifdef DX_PRINT_RVA
extern char __ImageBase;
#endif

__attribute__((noinline)) int dx_known_function(int value) {
  enum { kScale = 7, kOffset = 3 };
  return (value * kScale) + kOffset;
}

int main(void) {
  enum { kSample = 6 };
  printf("%d\n", dx_known_function(kSample));
#ifdef DX_PRINT_RVA
  printf("%lld\n",
         (long long)((char *)&dx_known_function - (char *)&__ImageBase));
#endif
  return 0;
}

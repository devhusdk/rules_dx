#include <stdio.h>

#include "known.h"

#ifdef DX_PRINT_RVA
#include <windows.h>

#include <libloaderapi.h>
#include <minwindef.h>
#include <stdint.h>
#endif

__attribute__((noinline)) int dx_known_function(int value) {
  enum { kScale = 7, kOffset = 3 };
  return (value * kScale) + kOffset;
}

int main(void) {
  enum { kSample = 6 };
  printf("%d\n", dx_known_function(kSample));
#ifdef DX_PRINT_RVA
  const HMODULE base = GetModuleHandleW(NULL);
  printf("%lld\n",
         (long long)((uintptr_t)&dx_known_function - (uintptr_t)base));
#endif
  return 0;
}

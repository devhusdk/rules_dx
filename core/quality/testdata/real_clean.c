#include "core/quality/testdata/real_clean.h"

#include <stdio.h>

int greet_c(void) {
  if (puts("hello") < 0) {
    return 1;
  }
  return 0;
}

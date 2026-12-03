// Seed C format fixture.
#include <stdio.h>

#include "cc/tests/fixtures/clang_format/Sample.h"

int greet(const char *name) {
  printf("hello %s\n", name);
  return 0;
}

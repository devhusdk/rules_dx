// Seed C lint fixture.
#include <stdio.h>

#include "cc/tests/fixtures/clang_tidy/Sample.h"

int greet(const char *name) {
  printf("hello %s\n", name);
  return 0;
}

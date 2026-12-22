#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cc/tests/fixtures/wasi/area.h"

#ifndef __wasip1__
#error "this test must build for WASI preview 1"
#endif

enum { LINE_LEN = 64, WIDTH = 6, HEIGHT = 7, AREA = 42 };

static int failed(const char *reason) {
  (void)fprintf(stderr, "%s\n", reason);
  return EXIT_FAILURE;
}

int main(int argc, char *const *argv) {
  if (Area(WIDTH, HEIGHT) != AREA) {
    return failed("the library returned a wrong area");
  }
  if (argc != 2) {
    return failed("want the path of the input file as the only argument");
  }
  if (getenv("TEST_TMPDIR") != NULL) {
    return failed("the guest sees a variable nobody declared");
  }
  const char *declared = getenv("DX_WASI_DECLARED");
  if (declared == NULL || strcmp(declared, "declared") != 0) {
    return failed("DX_WASI_DECLARED did not arrive");
  }
  FILE *input = fopen(argv[1], "r");
  if (input == NULL) {
    return failed("cannot open the input file");
  }
  char line[LINE_LEN] = {0};
  const char *got = fgets(line, sizeof line, input);
  (void)fclose(input);
  if (got == NULL || strcmp(line, "staged input\n") != 0) {
    return failed("the input file has other contents");
  }
  return EXIT_SUCCESS;
}

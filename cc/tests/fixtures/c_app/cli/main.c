#include <stddef.h>
#include <stdio.h>

#include "cc/tests/fixtures/c_app/cli/cli.h"

int main(int argc, char **argv) {
  const int status = cli_run(argc, (const char *const *)argv, stdout, stderr);
  return fflush(NULL) == 0 ? status : 1;
}
